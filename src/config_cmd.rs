use crate::graph::ModuleGraph;
use ignore::WalkBuilder;
use rayon::prelude::*;
use roxmltree::Document;
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use tree_sitter::{Node, Parser};

#[derive(Debug, Clone, Serialize)]
pub struct ConfigParamOccurrence {
    pub key: String,
    pub kind: String, // "xml_record" | "settings_field" | "get_param" | "set_param"
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConfigReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_module: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_filter: Option<String>,
    pub only_local: bool,
    pub modules_scanned: usize,
    pub unique_keys_count: usize,
    pub occurrences_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub occurrences: Vec<ConfigParamOccurrence>,
}

#[derive(Debug, Clone)]
pub struct ConfigQuery<'a> {
    pub scope_module: Option<&'a str>,
    pub key_filter: Option<&'a str>,
    pub only_local: bool,
}

const SECRET_MARKERS: &[&str] = &[
    "secret",
    "token",
    "password",
    "passwd",
    "api_key",
    "apikey",
    "private_key",
    "credential",
];

fn is_secret_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    SECRET_MARKERS.iter().any(|m| lower.contains(m))
}

fn walk_py_files(mod_path: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let walker = WalkBuilder::new(mod_path)
        .hidden(true)
        .git_ignore(true)
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            let name = entry.file_name().to_str().unwrap_or("");
            !matches!(name, "__pycache__" | "static" | "migrations" | "tests")
        })
        .build();
    for entry in walker.flatten() {
        let p = entry.path();
        if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("py") {
            let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if fname != "__manifest__.py" && fname != "__init__.py" {
                files.push(p.to_path_buf());
            }
        }
    }
    files.sort();
    files
}

fn extract_py_str(node: Node<'_>, src: &[u8]) -> Option<String> {
    if node.kind() != "string" && node.kind() != "concatenated_string" {
        return None;
    }
    if node.kind() == "concatenated_string" {
        let mut out = String::new();
        let mut c = node.walk();
        for ch in node.named_children(&mut c) {
            if let Some(s) = extract_py_str(ch, src) {
                out.push_str(&s);
            }
        }
        return Some(out);
    }
    let raw = node.utf8_text(src).ok()?;
    let s = raw.trim_start_matches(['r', 'R', 'u', 'U', 'b', 'B', 'f', 'F']);
    for q in ["\"\"\"", "'''", "\"", "'"] {
        if s.len() >= q.len() * 2 && s.starts_with(q) && s.ends_with(q) {
            return Some(s[q.len()..s.len() - q.len()].to_string());
        }
    }
    None
}

struct PyFileCtx<'a> {
    bytes: &'a [u8],
    mod_name: &'a str,
    is_local: bool,
    canon: &'a str,
    rel: &'a str,
}

fn scan_py_node(
    node: Node<'_>,
    ctx: &PyFileCtx<'_>,
    enclosing_field: Option<&str>,
    out: &mut Vec<ConfigParamOccurrence>,
) {
    let bytes = ctx.bytes;
    let mut next_field = enclosing_field;
    if node.kind() == "assignment" {
        if let Some(lhs) = node.child_by_field_name("left") {
            if let Ok(name) = lhs.utf8_text(bytes) {
                if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    next_field = Some(name);
                }
            }
        }
    }

    if node.kind() == "call" {
        if let Some(func) = node.child_by_field_name("function") {
            let fn_attr = if func.kind() == "attribute" {
                func.child_by_field_name("attribute")
                    .and_then(|n| n.utf8_text(bytes).ok())
                    .unwrap_or("")
            } else {
                ""
            };
            let fn_full = func.utf8_text(bytes).unwrap_or("");

            if fn_attr == "get_param" || fn_attr == "set_param" {
                if let Some(args) = node.child_by_field_name("arguments") {
                    let mut ac = args.walk();
                    let mut key = None;
                    let mut pos = 0usize;
                    for arg in args.named_children(&mut ac) {
                        if arg.kind() == "keyword_argument" {
                            if arg
                                .child_by_field_name("name")
                                .and_then(|n| n.utf8_text(bytes).ok())
                                == Some("key")
                            {
                                key = arg
                                    .child_by_field_name("value")
                                    .and_then(|v| extract_py_str(v, bytes));
                            }
                        } else if arg.kind() != "comment" {
                            if pos == 0 && key.is_none() {
                                key = extract_py_str(arg, bytes);
                            }
                            pos += 1;
                        }
                    }
                    if let Some(k) = key {
                        out.push(ConfigParamOccurrence {
                            key: k,
                            kind: fn_attr.to_string(),
                            module: ctx.mod_name.to_string(),
                            is_local: ctx.is_local,
                            path: ctx.canon.to_string(),
                            file: ctx.rel.to_string(),
                            line: node.start_position().row + 1,
                            detail: None,
                        });
                    }
                }
            } else if fn_full.starts_with("fields.") {
                if let Some(args) = node.child_by_field_name("arguments") {
                    let mut ac = args.walk();
                    for arg in args.named_children(&mut ac) {
                        if arg.kind() == "keyword_argument"
                            && arg
                                .child_by_field_name("name")
                                .and_then(|n| n.utf8_text(bytes).ok())
                                == Some("config_parameter")
                        {
                            if let Some(k) = arg
                                .child_by_field_name("value")
                                .and_then(|v| extract_py_str(v, bytes))
                            {
                                let detail = next_field.map(|f| format!("field {f}"));
                                out.push(ConfigParamOccurrence {
                                    key: k,
                                    kind: "settings_field".to_string(),
                                    module: ctx.mod_name.to_string(),
                                    is_local: ctx.is_local,
                                    path: ctx.canon.to_string(),
                                    file: ctx.rel.to_string(),
                                    line: arg.start_position().row + 1,
                                    detail,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    let mut c = node.walk();
    for ch in node.named_children(&mut c) {
        scan_py_node(ch, ctx, next_field, out);
    }
}

fn scan_module_config(graph: &ModuleGraph, mod_name: &str) -> Vec<ConfigParamOccurrence> {
    let Some(info) = graph.modules.get(mod_name) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let is_local = info.is_local;

    for rel in info.manifest.data.iter().chain(info.manifest.demo.iter()) {
        if !rel.ends_with(".xml") {
            continue;
        }
        let full = info.path.join(rel);
        let Ok(text) = fs::read_to_string(&full) else {
            continue;
        };
        if !text.contains("ir.config_parameter") {
            continue;
        }
        let Ok(doc) = Document::parse(&text) else {
            continue;
        };
        let canon = graph.resolve_file_path(mod_name, rel);

        for rec in doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "record")
        {
            if rec.attribute("model") != Some("ir.config_parameter") {
                continue;
            }
            let mut key = None;
            let mut value = None;
            for ch in rec
                .children()
                .filter(|c| c.is_element() && c.tag_name().name() == "field")
            {
                match ch.attribute("name").unwrap_or("") {
                    "key" => {
                        key = ch
                            .text()
                            .map(|t| t.trim().to_string())
                            .filter(|s| !s.is_empty())
                    }
                    "value" => {
                        value = ch
                            .text()
                            .map(|t| t.trim().to_string())
                            .filter(|s| !s.is_empty())
                    }
                    _ => {}
                }
            }
            if let Some(k) = key {
                let detail = if is_secret_key(&k) {
                    value.map(|_| "<redacted>".to_string())
                } else {
                    value
                };
                out.push(ConfigParamOccurrence {
                    key: k,
                    kind: "xml_record".to_string(),
                    module: mod_name.to_string(),
                    is_local,
                    path: canon.clone(),
                    file: rel.clone(),
                    line: doc.text_pos_at(rec.range().start).row as usize,
                    detail,
                });
            }
        }
    }

    for py_file in walk_py_files(&info.path) {
        let Ok(src) = fs::read_to_string(&py_file) else {
            continue;
        };
        if !(src.contains("config_parameter")
            || src.contains("get_param")
            || src.contains("set_param"))
        {
            continue;
        }
        let mut parser = Parser::new();
        let lang = tree_sitter_python::LANGUAGE.into();
        if parser.set_language(&lang).is_err() {
            continue;
        }
        let Some(tree) = parser.parse(&src, None) else {
            continue;
        };
        let rel = py_file
            .strip_prefix(&info.path)
            .unwrap_or(&py_file)
            .to_string_lossy()
            .replace('\\', "/");
        let canon = graph.resolve_file_path(mod_name, &rel);
        let ctx = PyFileCtx {
            bytes: src.as_bytes(),
            mod_name,
            is_local,
            canon: &canon,
            rel: &rel,
        };
        scan_py_node(tree.root_node(), &ctx, None, &mut out);
    }

    out
}

pub fn inspect_config(
    graph: &ModuleGraph,
    query: &ConfigQuery<'_>,
) -> Result<ConfigReport, String> {
    let module_names: Vec<String> = if let Some(scope) = query.scope_module {
        graph
            .deps_report(scope)?
            .search_universe
            .into_iter()
            .map(|m| m.name)
            .collect()
    } else if query.only_local {
        graph
            .load_order
            .iter()
            .filter(|m| graph.is_local_module(m))
            .cloned()
            .collect()
    } else {
        graph.load_order.clone()
    };

    let mut occurrences: Vec<ConfigParamOccurrence> = module_names
        .par_iter()
        .flat_map(|name| scan_module_config(graph, name))
        .collect();

    if query.only_local {
        occurrences.retain(|o| o.is_local);
    }
    if let Some(kf) = query.key_filter {
        let needle = kf.to_ascii_lowercase();
        occurrences.retain(|o| o.key.to_ascii_lowercase().contains(&needle));
    }

    let order = |m: &str| graph.order_index.get(m).copied().unwrap_or(usize::MAX);
    occurrences.sort_by_key(|o| (o.key.clone(), order(&o.module), o.file.clone(), o.line));

    let keys_set: BTreeSet<String> = occurrences.iter().map(|o| o.key.clone()).collect();
    let keys: Vec<String> = keys_set.into_iter().collect();

    Ok(ConfigReport {
        scope_module: query.scope_module.map(String::from),
        key_filter: query.key_filter.map(String::from),
        only_local: query.only_local,
        modules_scanned: module_names.len(),
        unique_keys_count: keys.len(),
        occurrences_count: occurrences.len(),
        keys,
        occurrences,
    })
}

pub fn render_config_text(r: &ConfigReport) -> String {
    let mut lines = Vec::new();
    let local_note = if r.only_local {
        " [only-local; pass --all for full workspace]"
    } else {
        ""
    };
    lines.push(format!(
        "Config parameters (ir.config_parameter){local_note} | scanned {} modules | {} unique key(s) | {} occurrence(s)",
        r.modules_scanned, r.unique_keys_count, r.occurrences_count
    ));

    for o in &r.occurrences {
        let tag = if o.is_local { " [local]" } else { "" };
        let detail = o
            .detail
            .as_deref()
            .map(|d| format!(" = {d}"))
            .unwrap_or_default();
        lines.push(format!(
            "  - [{}]{tag} [{}] {}{detail} ({}:{})",
            o.module, o.kind, o.key, o.path, o.line
        ));
    }

    lines.join("\n")
}
