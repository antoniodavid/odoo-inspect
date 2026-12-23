use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tree_sitter::{Node, Parser};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum AutoInstall {
    Bool(bool),
    Modules(Vec<String>),
}

impl Default for AutoInstall {
    fn default() -> Self {
        AutoInstall::Bool(false)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AssetSpec {
    pub directive: String,
    pub target: Option<String>,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Manifest {
    pub name: Option<String>,
    pub version: Option<String>,
    pub license: Option<String>,
    pub depends: Vec<String>,
    pub auto_install: AutoInstall,
    pub installable: bool,
    pub data: Vec<String>,
    pub demo: Vec<String>,
    pub security_files: Vec<String>,
    pub assets: BTreeMap<String, Vec<AssetSpec>>,
}

#[derive(Debug, Clone)]
enum PyValue {
    Str(String),
    List(Vec<PyValue>),
    Bool(bool),
    Dict(BTreeMap<String, PyValue>),
    Other,
}

pub fn parse_manifest(path: &Path) -> Result<Manifest, String> {
    let source = fs::read_to_string(path)
        .map_err(|e| format!("failed to read manifest {}: {e}", path.display()))?;
    parse_manifest_str(&source)
}

pub fn parse_manifest_str(source: &str) -> Result<Manifest, String> {
    let mut parser = Parser::new();
    let lang = tree_sitter_python::LANGUAGE.into();
    parser
        .set_language(&lang)
        .map_err(|e| format!("failed to load python grammar: {e}"))?;

    let tree = parser
        .parse(source, None)
        .ok_or_else(|| "failed to parse manifest".to_string())?;
    let bytes = source.as_bytes();
    let root = tree.root_node();

    let dict_node = find_top_level_dict(root)
        .ok_or_else(|| "manifest does not contain a top-level dictionary literal".to_string())?;

    let PyValue::Dict(map) = eval_node(dict_node, bytes) else {
        return Err("manifest top-level expression is not a dict".to_string());
    };

    let name = get_string(&map, "name");
    let version = get_string(&map, "version");
    let license = get_string(&map, "license");
    let depends = get_string_list(&map, "depends");
    let installable = match map.get("installable") {
        Some(PyValue::Bool(b)) => *b,
        _ => true,
    };
    let auto_install = match map.get("auto_install") {
        Some(PyValue::Bool(b)) => AutoInstall::Bool(*b),
        Some(PyValue::List(items)) => AutoInstall::Modules(extract_strings(items)),
        _ => AutoInstall::Bool(false),
    };
    let data = get_string_list(&map, "data");
    let demo = get_string_list(&map, "demo");
    let security_files = data
        .iter()
        .filter(|p| {
            p.ends_with("ir.model.access.csv") || p.ends_with("ir.access.csv")
        })
        .cloned()
        .collect();
    let assets = parse_assets_map(&map);

    Ok(Manifest {
        name,
        version,
        license,
        depends,
        auto_install,
        installable,
        data,
        demo,
        security_files,
        assets,
    })
}

fn parse_assets_map(map: &BTreeMap<String, PyValue>) -> BTreeMap<String, Vec<AssetSpec>> {
    let mut assets = BTreeMap::new();
    let Some(PyValue::Dict(dict)) = map.get("assets") else {
        return assets;
    };
    for (bundle, val) in dict {
        let PyValue::List(items) = val else {
            continue;
        };
        let mut specs = Vec::new();
        for item in items {
            match item {
                PyValue::Str(p) => specs.push(AssetSpec {
                    directive: "append".to_string(),
                    target: None,
                    path: p.clone(),
                }),
                PyValue::List(parts) => {
                    let strs = extract_strings(parts);
                    if strs.len() == 2 {
                        specs.push(AssetSpec {
                            directive: strs[0].clone(),
                            target: None,
                            path: strs[1].clone(),
                        });
                    } else if strs.len() >= 3 {
                        specs.push(AssetSpec {
                            directive: strs[0].clone(),
                            target: Some(strs[1].clone()),
                            path: strs[2].clone(),
                        });
                    }
                }
                _ => {}
            }
        }
        assets.insert(bundle.clone(), specs);
    }
    assets
}

fn find_top_level_dict(root: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        if child.kind() == "dictionary" {
            return Some(child);
        }
        if child.kind() == "expression_statement" {
            let mut inner = child.walk();
            for sub in child.children(&mut inner) {
                if sub.kind() == "dictionary" {
                    return Some(sub);
                }
            }
        }
    }
    None
}

fn eval_node(node: Node<'_>, src: &[u8]) -> PyValue {
    match node.kind() {
        "dictionary" => {
            let mut map = BTreeMap::new();
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() == "pair" {
                    let key_node = child.child_by_field_name("key");
                    let val_node = child.child_by_field_name("value");
                    if let (Some(k), Some(v)) = (key_node, val_node) {
                        if let PyValue::Str(key_str) = eval_node(k, src) {
                            map.insert(key_str, eval_node(v, src));
                        }
                    }
                }
            }
            PyValue::Dict(map)
        }
        "list" | "tuple" | "set" => {
            let mut items = Vec::new();
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() != "comment" {
                    items.push(eval_node(child, src));
                }
            }
            PyValue::List(items)
        }
        "string" => PyValue::Str(decode_python_string(node, src)),
        "concatenated_string" => {
            let mut buf = String::new();
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() == "string" {
                    buf.push_str(&decode_python_string(child, src));
                }
            }
            PyValue::Str(buf)
        }
        "true" => PyValue::Bool(true),
        "false" => PyValue::Bool(false),
        "parenthesized_expression" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() != "comment" {
                    return eval_node(child, src);
                }
            }
            PyValue::Other
        }
        _ => PyValue::Other,
    }
}

fn decode_python_string(node: Node<'_>, src: &[u8]) -> String {
    let mut cursor = node.walk();
    let mut out = String::new();
    let mut saw_content = false;
    for child in node.named_children(&mut cursor) {
        if child.kind() == "string_content" {
            saw_content = true;
            if let Ok(s) = child.utf8_text(src) {
                out.push_str(s);
            }
        } else if child.kind() == "escape_sequence" {
            saw_content = true;
            if let Ok(esc) = child.utf8_text(src) {
                out.push_str(&unescape(esc));
            }
        }
    }
    if !saw_content {
        if let Ok(raw) = node.utf8_text(src) {
            return strip_python_quotes(raw);
        }
    }
    out
}

fn strip_python_quotes(raw: &str) -> String {
    let s = raw.trim_start_matches(['r', 'R', 'u', 'U', 'b', 'B', 'f', 'F']);
    for q in ["\"\"\"", "'''", "\"", "'"] {
        if s.len() >= q.len() * 2 && s.starts_with(q) && s.ends_with(q) {
            return s[q.len()..s.len() - q.len()].to_string();
        }
    }
    s.to_string()
}

fn unescape(esc: &str) -> String {
    match esc {
        "\\n" => "\n".to_string(),
        "\\t" => "\t".to_string(),
        "\\r" => "\r".to_string(),
        "\\\\" => "\\".to_string(),
        "\\'" => "'".to_string(),
        "\\\"" => "\"".to_string(),
        other => other.to_string(),
    }
}

fn get_string(map: &BTreeMap<String, PyValue>, key: &str) -> Option<String> {
    match map.get(key) {
        Some(PyValue::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

fn get_string_list(map: &BTreeMap<String, PyValue>, key: &str) -> Vec<String> {
    match map.get(key) {
        Some(PyValue::List(items)) => extract_strings(items),
        _ => Vec::new(),
    }
}

fn extract_strings(items: &[PyValue]) -> Vec<String> {
    items
        .iter()
        .filter_map(|v| match v {
            PyValue::Str(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}
