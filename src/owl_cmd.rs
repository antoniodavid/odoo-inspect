use crate::graph::ModuleGraph;
use ignore::WalkBuilder;
use rayon::prelude::*;
use roxmltree::Document;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct AssetBundleEntry {
    pub module: String,
    pub is_local: bool,
    pub bundle: String,
    pub directive: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub spec: String,
    pub manifest_path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct OwlComponentInfo {
    pub module: String,
    pub is_local: bool,
    pub name: String,
    pub extends: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template_path: Option<String>,
    pub path: String,
    pub file: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegistryEntryInfo {
    pub module: String,
    pub is_local: bool,
    pub category: String,
    pub key: String,
    pub path: String,
    pub file: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct JsPatchInfo {
    pub module: String,
    pub is_local: bool,
    pub target: String,
    pub path: String,
    pub file: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClientTemplateInfo {
    pub module: String,
    pub is_local: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t_inherit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t_inherit_mode: Option<String>,
    pub path: String,
    pub file: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct OwlReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_module: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundle_filter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol_filter: Option<String>,
    pub only_local: bool,
    pub modules_scanned: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub asset_entries: Vec<AssetBundleEntry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<OwlComponentInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub registries: Vec<RegistryEntryInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub patches: Vec<JsPatchInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub templates: Vec<ClientTemplateInfo>,
}

#[derive(Debug, Clone)]
pub struct OwlQuery<'a> {
    pub scope_module: Option<&'a str>,
    pub bundle: Option<&'a str>,
    pub symbol: Option<&'a str>,
    pub only_local: bool,
}

#[derive(Default)]
struct ModuleOwlScan {
    asset_entries: Vec<AssetBundleEntry>,
    components: Vec<OwlComponentInfo>,
    registries: Vec<RegistryEntryInfo>,
    patches: Vec<JsPatchInfo>,
    templates: Vec<ClientTemplateInfo>,
}

fn line_at(text: &str, byte_idx: usize) -> usize {
    text[..byte_idx.min(text.len())]
        .bytes()
        .filter(|b| *b == b'\n')
        .count()
        + 1
}

fn walk_static_files(mod_path: &Path) -> Vec<PathBuf> {
    let static_src = mod_path.join("static/src");
    if !static_src.is_dir() {
        return Vec::new();
    }
    let mut files = Vec::new();
    let walker = WalkBuilder::new(&static_src)
        .hidden(true)
        .git_ignore(true)
        .filter_entry(|entry| {
            let name = entry.file_name().to_str().unwrap_or("");
            name != "lib" && name != "node_modules"
        })
        .build();
    for entry in walker.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if fname.ends_with(".min.js") {
            continue;
        }
        if matches!(
            p.extension().and_then(|e| e.to_str()),
            Some("js" | "ts" | "mjs" | "xml")
        ) {
            files.push(p.to_path_buf());
        }
    }
    files.sort();
    files
}

fn read_quoted_string(s: &str) -> Option<(String, usize)> {
    let trimmed = s.trim_start();
    let leading = s.len() - trimmed.len();
    let quote = trimmed
        .chars()
        .next()
        .filter(|c| *c == '"' || *c == '\'' || *c == '`')?;
    let rest = &trimmed[quote.len_utf8()..];
    let end = rest.find(quote)?;
    let val = rest[..end].to_string();
    let consumed = leading + quote.len_utf8() + end + quote.len_utf8();
    Some((val, consumed))
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

fn parse_js_owl(
    mod_name: &str,
    is_local: bool,
    canon_path: &str,
    rel: &str,
    src: &str,
    scan: &mut ModuleOwlScan,
) {
    // 1. Components (`class Foo extends Bar`) + enclosing `static template = "..."`
    let mut search = 0usize;
    let mut class_spans: Vec<(usize, usize, String, String)> = Vec::new();
    while let Some(pos) = src[search..].find("class ") {
        let abs = search + pos;
        let prev_ok = abs == 0 || !src[..abs].chars().next_back().is_some_and(is_ident_char);
        search = abs + 6;
        if !prev_ok {
            continue;
        }
        let after = &src[search..];
        let name_len = after
            .find(|c: char| !is_ident_char(c))
            .unwrap_or(after.len());
        if name_len == 0 {
            continue;
        }
        let cls_name = after[..name_len].to_string();
        let rest = after[name_len..].trim_start();
        let Some(after_ext) = rest.strip_prefix("extends ") else {
            continue;
        };
        let ext_trimmed = after_ext.trim_start();
        let base_len = ext_trimmed
            .find(|c: char| !is_ident_char(c) && c != '.')
            .unwrap_or(ext_trimmed.len());
        if base_len == 0 {
            continue;
        }
        let base = ext_trimmed[..base_len].to_string();
        let brace_search = &ext_trimmed[base_len..];
        if let Some(rel_brace) = brace_search.find('{') {
            let line = line_at(src, abs);
            let body_start = src.len() - brace_search.len() + rel_brace;
            class_spans.push((abs, body_start, cls_name, base));
            let _ = line;
        }
    }

    for (idx, (decl_pos, body_start, cls_name, base)) in class_spans.iter().enumerate() {
        let end_bound = class_spans.get(idx + 1).map(|s| s.0).unwrap_or(src.len());
        let body_slice = &src[*body_start..end_bound];
        let template = extract_static_template(body_slice);
        scan.components.push(OwlComponentInfo {
            module: mod_name.to_string(),
            is_local,
            name: cls_name.clone(),
            extends: base.clone(),
            template,
            template_path: None,
            path: canon_path.to_string(),
            file: rel.to_string(),
            line: line_at(src, *decl_pos),
        });
    }

    // 2. Registry entries (`registry.category("cat").add("key", ...)`, allowing whitespace/newlines)
    let mut rpos = 0usize;
    while let Some(found) = src[rpos..].find(".category(") {
        let abs = rpos + found;
        rpos = abs + ".category(".len();
        let after_cat = &src[rpos..];
        let Some((cat, consumed)) = read_quoted_string(after_cat) else {
            continue;
        };
        let after_cat_str = after_cat[consumed..].trim_start();
        let Some(after_close) = after_cat_str.strip_prefix(')') else {
            continue;
        };
        let after_paren = after_close.trim_start();
        let Some(after_add) = after_paren.strip_prefix(".add(") else {
            continue;
        };
        let Some((key, _)) = read_quoted_string(after_add) else {
            continue;
        };
        scan.registries.push(RegistryEntryInfo {
            module: mod_name.to_string(),
            is_local,
            category: cat,
            key,
            path: canon_path.to_string(),
            file: rel.to_string(),
            line: line_at(src, abs),
        });
    }

    // 3. `patch(<Target>, ...)` calls (ignoring `function patch` / `import`)
    let mut ppos = 0usize;
    while let Some(found) = src[ppos..].find("patch(") {
        let abs = ppos + found;
        ppos = abs + "patch(".len();
        let before = src[..abs].trim_end();
        if before.ends_with("function")
            || before.ends_with('.')
            || before.chars().next_back().is_some_and(is_ident_char)
        {
            continue;
        }
        let after = &src[ppos..];
        let Some(comma_or_end) = after.find([',', ')']) else {
            continue;
        };
        let target = after[..comma_or_end]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if target.is_empty() || target.contains('=') || target.len() > 100 {
            continue;
        }
        scan.patches.push(JsPatchInfo {
            module: mod_name.to_string(),
            is_local,
            target,
            path: canon_path.to_string(),
            file: rel.to_string(),
            line: line_at(src, abs),
        });
    }
}

fn extract_static_template(body_slice: &str) -> Option<String> {
    let mut pos = 0usize;
    while let Some(found) = body_slice[pos..].find("static") {
        let abs = pos + found;
        pos = abs + "static".len();
        let prev_ok = abs == 0
            || !body_slice[..abs]
                .chars()
                .next_back()
                .is_some_and(is_ident_char);
        if !prev_ok {
            continue;
        }
        let rest = body_slice[pos..].trim_start();
        let Some(after_tmpl) = rest.strip_prefix("template") else {
            continue;
        };
        let after_eq = after_tmpl.trim_start().strip_prefix('=')?;
        let (name, _) = read_quoted_string(after_eq)?;
        return Some(name);
    }
    None
}

fn parse_client_xml(
    mod_name: &str,
    is_local: bool,
    canon_path: &str,
    rel: &str,
    src: &str,
    scan: &mut ModuleOwlScan,
) {
    let Ok(doc) = Document::parse(src) else {
        return;
    };
    for node in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "t")
    {
        let t_name = node
            .attribute("t-name")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let t_inherit = node
            .attribute("t-inherit")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        if t_name.is_none() && t_inherit.is_none() {
            continue;
        }
        let t_inherit_mode = node
            .attribute("t-inherit-mode")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let line = doc.text_pos_at(node.range().start).row as usize;
        scan.templates.push(ClientTemplateInfo {
            module: mod_name.to_string(),
            is_local,
            t_name,
            t_inherit,
            t_inherit_mode,
            path: canon_path.to_string(),
            file: rel.to_string(),
            line,
        });
    }
}

fn scan_module_owl(graph: &ModuleGraph, mod_name: &str) -> ModuleOwlScan {
    let mut scan = ModuleOwlScan::default();
    let Some(info) = graph.modules.get(mod_name) else {
        return scan;
    };
    let manifest_path = graph.resolve_file_path(mod_name, "__manifest__.py");
    for (bundle, specs) in &info.manifest.assets {
        for spec in specs {
            scan.asset_entries.push(AssetBundleEntry {
                module: mod_name.to_string(),
                is_local: info.is_local,
                bundle: bundle.clone(),
                directive: spec.directive.clone(),
                target: spec.target.clone(),
                spec: spec.path.clone(),
                manifest_path: manifest_path.clone(),
            });
        }
    }

    for file_path in walk_static_files(&info.path) {
        let Ok(src) = fs::read_to_string(&file_path) else {
            continue;
        };
        let rel = file_path
            .strip_prefix(&info.path)
            .unwrap_or(&file_path)
            .to_string_lossy()
            .replace('\\', "/");
        let canon = graph.resolve_file_path(mod_name, &rel);
        if file_path.extension().and_then(|e| e.to_str()) == Some("xml") {
            parse_client_xml(mod_name, info.is_local, &canon, &rel, &src, &mut scan);
        } else {
            parse_js_owl(mod_name, info.is_local, &canon, &rel, &src, &mut scan);
        }
    }

    scan
}

pub fn inspect_owl(graph: &ModuleGraph, query: &OwlQuery<'_>) -> Result<OwlReport, String> {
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

    let scans: Vec<ModuleOwlScan> = module_names
        .par_iter()
        .map(|name| scan_module_owl(graph, name))
        .collect();

    let mut asset_entries = Vec::new();
    let mut components = Vec::new();
    let mut registries = Vec::new();
    let mut patches = Vec::new();
    let mut templates = Vec::new();

    for s in scans {
        asset_entries.extend(s.asset_entries);
        components.extend(s.components);
        registries.extend(s.registries);
        patches.extend(s.patches);
        templates.extend(s.templates);
    }

    // Resolve template_path against ALL scanned templates before filtering
    let template_paths: BTreeMap<String, String> = templates
        .iter()
        .filter_map(|t| t.t_name.as_ref().map(|n| (n.clone(), t.path.clone())))
        .collect();
    for c in &mut components {
        if let Some(ref tn) = c.template {
            c.template_path = template_paths.get(tn).cloned();
        }
    }

    if query.only_local {
        asset_entries.retain(|a| a.is_local);
        components.retain(|c| c.is_local);
        registries.retain(|r| r.is_local);
        patches.retain(|p| p.is_local);
        templates.retain(|t| t.is_local);
    }

    if let Some(bundle) = query.bundle {
        asset_entries.retain(|a| a.bundle == bundle);
    }

    if let Some(sym) = query.symbol {
        let needle = sym.to_ascii_lowercase();
        components.retain(|c| {
            c.name.to_ascii_lowercase().contains(&needle)
                || c.template
                    .as_deref()
                    .is_some_and(|t| t.to_ascii_lowercase().contains(&needle))
        });
        registries.retain(|r| {
            r.key.to_ascii_lowercase().contains(&needle)
                || r.category.to_ascii_lowercase().contains(&needle)
        });
        patches.retain(|p| p.target.to_ascii_lowercase().contains(&needle));
        templates.retain(|t| {
            t.t_name
                .as_deref()
                .is_some_and(|n| n.to_ascii_lowercase().contains(&needle))
                || t.t_inherit
                    .as_deref()
                    .is_some_and(|n| n.to_ascii_lowercase().contains(&needle))
        });
    }

    let order = |m: &str| graph.order_index.get(m).copied().unwrap_or(usize::MAX);
    asset_entries.sort_by_key(|a| (a.bundle.clone(), order(&a.module), a.spec.clone()));
    components.sort_by_key(|c| (order(&c.module), c.file.clone(), c.line));
    registries.sort_by_key(|r| (order(&r.module), r.category.clone(), r.key.clone()));
    patches.sort_by_key(|p| (order(&p.module), p.file.clone(), p.line));
    templates.sort_by_key(|t| (order(&t.module), t.file.clone(), t.line));

    Ok(OwlReport {
        scope_module: query.scope_module.map(String::from),
        bundle_filter: query.bundle.map(String::from),
        symbol_filter: query.symbol.map(String::from),
        only_local: query.only_local,
        modules_scanned: module_names.len(),
        asset_entries,
        components,
        registries,
        patches,
        templates,
    })
}

pub fn render_owl_text(r: &OwlReport) -> String {
    let mut lines = Vec::new();
    let local_note = if r.only_local {
        " [only-local; pass --all for full workspace]"
    } else {
        ""
    };
    lines.push(format!(
        "OWL / Assets{local_note} | scanned {} modules | {} assets | {} components | {} registries | {} patches | {} templates",
        r.modules_scanned,
        r.asset_entries.len(),
        r.components.len(),
        r.registries.len(),
        r.patches.len(),
        r.templates.len()
    ));

    if !r.components.is_empty() {
        lines.push("\nComponents:".to_string());
        for c in &r.components {
            let tag = if c.is_local { " [local]" } else { "" };
            let tmpl = c
                .template
                .as_deref()
                .map(|t| format!(" template={t}"))
                .unwrap_or_default();
            lines.push(format!(
                "  - [{}]{tag} class {} extends {}{tmpl} ({}:{})",
                c.module, c.name, c.extends, c.path, c.line
            ));
            if let Some(ref tp) = c.template_path {
                lines.push(format!("      template_path: {tp}"));
            }
        }
    }

    if !r.registries.is_empty() {
        lines.push("\nRegistries:".to_string());
        for reg in &r.registries {
            let tag = if reg.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - [{}]{tag} {}.add(\"{}\") ({}:{})",
                reg.module, reg.category, reg.key, reg.path, reg.line
            ));
        }
    }

    if !r.patches.is_empty() {
        lines.push("\nPatches:".to_string());
        for p in &r.patches {
            let tag = if p.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - [{}]{tag} patch({}) ({}:{})",
                p.module, p.target, p.path, p.line
            ));
        }
    }

    if !r.templates.is_empty() {
        lines.push("\nClient QWeb templates:".to_string());
        for t in &r.templates {
            let tag = if t.is_local { " [local]" } else { "" };
            let desc = match (&t.t_name, &t.t_inherit) {
                (Some(n), Some(i)) => format!("t-name={n} t-inherit={i}"),
                (Some(n), None) => format!("t-name={n}"),
                (None, Some(i)) => format!("t-inherit={i}"),
                (None, None) => "?".to_string(),
            };
            lines.push(format!(
                "  - [{}]{tag} {desc} ({}:{})",
                t.module, t.path, t.line
            ));
        }
    }

    if !r.asset_entries.is_empty() {
        lines.push("\nAsset bundles:".to_string());
        for a in &r.asset_entries {
            let tag = if a.is_local { " [local]" } else { "" };
            let dir = match &a.target {
                Some(tgt) => format!("{}({tgt})", a.directive),
                None => a.directive.clone(),
            };
            lines.push(format!(
                "  - [{}]{tag} [{}] {dir} {}",
                a.module, a.bundle, a.spec
            ));
        }
    }

    lines.join("\n")
}
