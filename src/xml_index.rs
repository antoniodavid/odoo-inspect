use crate::graph::ModuleGraph;
use crate::model_cmd::{collect_all_model_names, parse_csv_line};
use rayon::prelude::*;
use roxmltree::{Document, Node};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct XpathOp {
    pub expr: String,
    pub position: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct XmlDef {
    pub xmlid: String,
    pub module: String,
    pub is_local: bool,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inherit_id: Option<String>,
    pub priority: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    pub path: String,
    pub file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub xpaths: Vec<XpathOp>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub t_calls: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelViewEntry {
    pub xmlid: String,
    pub module: String,
    pub is_local: bool,
    pub priority: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    pub path: String,
    pub file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<XmlTreeNode>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelViewsReport {
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_module: Option<String>,
    pub only_local: bool,
    pub modules_scanned: usize,
    pub base_views_count: usize,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub by_type: BTreeMap<String, Vec<ModelViewEntry>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub orphan_extensions: Vec<XmlDef>,
}

#[derive(Debug, Clone, Serialize)]
pub struct XmlTreeNode {
    pub xmlid: String,
    pub module: String,
    pub is_local: bool,
    pub kind: String,
    pub priority: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    pub path: String,
    pub file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub xpaths: Vec<XpathOp>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<XmlTreeNode>,
}

#[derive(Debug, Clone, Serialize)]
pub struct XmlChainReport {
    pub query: String,
    pub found: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_module: Option<String>,
    pub modules_scanned: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ancestors: Vec<XmlDef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<XmlDef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub descendants: Vec<XmlTreeNode>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub t_calls_out: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub t_calls_in: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RefFinding {
    pub ref_value: String,
    pub kind: String,
    pub path: String,
    pub file: String,
    pub line: usize,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VerifyRefsReport {
    pub module: String,
    pub ok: bool,
    pub phase2_scanned: bool,
    pub modules_scanned: usize,
    pub refs_checked: usize,
    pub models_checked: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing_refs: Vec<RefFinding>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub undeclared_dependencies: Vec<RefFinding>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dynamic_refs: Vec<RefFinding>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub xml_parse_errors: Vec<String>,
}

struct ModuleXmlScan {
    defs: Vec<XmlDef>,
    extra_xmlids: Vec<String>,
    refs: Vec<ExtractedRef>,
    parse_errors: Vec<String>,
}

#[derive(Debug, Clone)]
struct ExtractedRef {
    raw: String,
    kind: &'static str, // "xmlid" | "model" | "dynamic"
    file: String,
    line: usize,
}

fn manifest_xml_files(mod_path: &Path, data: &[String], demo: &[String]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    for rel in data.iter().chain(demo.iter()) {
        if !rel.ends_with(".xml") {
            continue;
        }
        let full = mod_path.join(rel);
        if full.is_file() && seen.insert(full.clone()) {
            files.push(full);
        }
    }
    files
}

fn scan_module_xml(
    mod_name: &str,
    mod_path: &Path,
    data: &[String],
    demo: &[String],
) -> ModuleXmlScan {
    let mut defs = Vec::new();
    let mut extra_xmlids = Vec::new();
    let mut refs = Vec::new();
    let mut parse_errors = Vec::new();

    // Collect CSV IDs as valid definitions and security CSV refs
    for rel in data {
        if !rel.ends_with(".csv") {
            continue;
        }
        let full = mod_path.join(rel);
        let Ok(text) = fs::read_to_string(&full) else {
            continue;
        };
        let mut lines = text.lines().enumerate();
        let Some((_, header_line)) = lines.next() else {
            continue;
        };
        let headers: Vec<&str> = header_line.split(',').map(|s| s.trim()).collect();
        let col_idx =
            |names: &[&str]| -> Option<usize> { headers.iter().position(|h| names.contains(h)) };
        let id_i = col_idx(&["id"]);
        let model_i = col_idx(&["model_id:id", "model_id/id"]);
        let group_i = col_idx(&["group_id:id", "group_id/id"]);

        for (idx, line) in lines {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let cols = parse_csv_line(trimmed);
            if let Some(id) = id_i.and_then(|i| cols.get(i)).map(|s| s.trim()) {
                if !id.is_empty() {
                    extra_xmlids.push(qualify_id(mod_name, id));
                }
            }
            if let Some(mref) = model_i.and_then(|i| cols.get(i)).map(|s| s.trim()) {
                if !mref.is_empty() {
                    refs.push(ExtractedRef {
                        raw: mref.to_string(),
                        kind: "xmlid",
                        file: rel.clone(),
                        line: idx + 1,
                    });
                }
            }
            if let Some(gref) = group_i.and_then(|i| cols.get(i)).map(|s| s.trim()) {
                if !gref.is_empty() {
                    for g in gref.split(',') {
                        let g = g.trim().trim_start_matches(['!', '-']);
                        if !g.is_empty() {
                            refs.push(ExtractedRef {
                                raw: g.to_string(),
                                kind: "xmlid",
                                file: rel.clone(),
                                line: idx + 1,
                            });
                        }
                    }
                }
            }
        }
    }

    for xml_path in manifest_xml_files(mod_path, data, demo) {
        let rel = xml_path
            .strip_prefix(mod_path)
            .unwrap_or(&xml_path)
            .to_string_lossy()
            .replace('\\', "/");
        let Ok(text) = fs::read_to_string(&xml_path) else {
            continue;
        };
        let doc = match Document::parse(&text) {
            Ok(d) => d,
            Err(e) => {
                parse_errors.push(format!("{mod_name}/{rel}: {e}"));
                continue;
            }
        };

        for node in doc.descendants().filter(|n| n.is_element()) {
            let tag = node.tag_name().name();
            let line = doc.text_pos_at(node.range().start).row as usize;

            for attr_name in ["groups", "t-groups"] {
                if let Some(grps) = node.attribute(attr_name) {
                    extract_group_refs(grps, &rel, line, &mut refs);
                }
            }
            if tag == "attribute" && node.attribute("name") == Some("groups") {
                for op_attr in ["add", "remove"] {
                    if let Some(grps) = node.attribute(op_attr) {
                        extract_group_refs(grps, &rel, line, &mut refs);
                    }
                }
                if let Some(txt) = node.text() {
                    if !txt.trim().is_empty() {
                        extract_group_refs(txt, &rel, line, &mut refs);
                    }
                }
            }

            match tag {
                "record" => {
                    let id = node.attribute("id").unwrap_or("").trim();
                    let rec_model = node.attribute("model").unwrap_or("").trim();
                    if !rec_model.is_empty() {
                        refs.push(ExtractedRef {
                            raw: rec_model.to_string(),
                            kind: "model",
                            file: rel.clone(),
                            line,
                        });
                    }
                    if !id.is_empty() {
                        let xmlid = qualify_id(mod_name, id);
                        let mut inherit_id = None;
                        let mut priority = 16;
                        let mut target_model = None;
                        let mut view_type = None;
                        let mut mode = None;
                        let mut xpaths = Vec::new();
                        let mut t_calls = Vec::new();

                        for child in node.children().filter(|c| c.is_element()) {
                            let ctag = child.tag_name().name();
                            if ctag == "field" {
                                let fname = child.attribute("name").unwrap_or("");
                                match fname {
                                    "inherit_id" => {
                                        if let Some(r) = child.attribute("ref") {
                                            inherit_id = Some(qualify_id(mod_name, r.trim()));
                                        }
                                    }
                                    "priority" => {
                                        if let Some(ev) = child.attribute("eval") {
                                            if let Ok(p) = ev.trim().parse::<i32>() {
                                                priority = p;
                                            }
                                        } else if let Some(txt) = child.text() {
                                            if let Ok(p) = txt.trim().parse::<i32>() {
                                                priority = p;
                                            }
                                        }
                                    }
                                    "model"
                                        if rec_model == "ir.ui.view"
                                            || rec_model == "ir.actions.act_window" =>
                                    {
                                        if let Some(txt) = child.text() {
                                            let t = txt.trim();
                                            if !t.is_empty() {
                                                target_model = Some(t.to_string());
                                                refs.push(ExtractedRef {
                                                    raw: t.to_string(),
                                                    kind: "model",
                                                    file: rel.clone(),
                                                    line: doc.text_pos_at(child.range().start).row
                                                        as usize,
                                                });
                                            }
                                        }
                                    }
                                    "mode" if rec_model == "ir.ui.view" => {
                                        if let Some(txt) = child.text() {
                                            let t = txt.trim();
                                            if !t.is_empty() {
                                                mode = Some(t.to_string());
                                            }
                                        }
                                    }
                                    "arch" => {
                                        if rec_model == "ir.ui.view" {
                                            view_type = child
                                                .children()
                                                .find(|c| c.is_element())
                                                .map(|el| el.tag_name().name().to_string());
                                        }
                                        collect_xpaths_and_tcalls(
                                            child,
                                            &doc,
                                            mod_name,
                                            &mut xpaths,
                                            &mut t_calls,
                                        );
                                    }
                                    _ => {}
                                }
                            }
                        }

                        defs.push(XmlDef {
                            xmlid,
                            module: mod_name.to_string(),
                            is_local: false,
                            kind: if rec_model == "ir.ui.view" {
                                "view".to_string()
                            } else {
                                "record".to_string()
                            },
                            model: if rec_model.is_empty() {
                                None
                            } else {
                                Some(rec_model.to_string())
                            },
                            target_model,
                            view_type,
                            inherit_id,
                            priority,
                            mode,
                            path: String::new(),
                            file: rel.clone(),
                            line,
                            xpaths,
                            t_calls,
                        });
                    }
                }
                "template" => {
                    if let Some(id) = node
                        .attribute("id")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        let xmlid = qualify_id(mod_name, id);
                        let inherit_id = node
                            .attribute("inherit_id")
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(|r| {
                                refs.push(ExtractedRef {
                                    raw: r.to_string(),
                                    kind: "xmlid",
                                    file: rel.clone(),
                                    line,
                                });
                                qualify_id(mod_name, r)
                            });
                        let priority = node
                            .attribute("priority")
                            .and_then(|p| p.trim().parse::<i32>().ok())
                            .unwrap_or(16);
                        let mut xpaths = Vec::new();
                        let mut t_calls = Vec::new();
                        collect_xpaths_and_tcalls(node, &doc, mod_name, &mut xpaths, &mut t_calls);
                        defs.push(XmlDef {
                            xmlid,
                            module: mod_name.to_string(),
                            is_local: false,
                            kind: "template".to_string(),
                            model: Some("ir.ui.view".to_string()),
                            target_model: None,
                            view_type: Some("qweb".to_string()),
                            inherit_id,
                            priority,
                            mode: node.attribute("mode").map(String::from),
                            path: String::new(),
                            file: rel.clone(),
                            line,
                            xpaths,
                            t_calls,
                        });
                    }
                }
                "menuitem" => {
                    if let Some(id) = node
                        .attribute("id")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        extra_xmlids.push(qualify_id(mod_name, id));
                    }
                    for attr in ["parent", "action"] {
                        if let Some(val) = node
                            .attribute(attr)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            refs.push(ExtractedRef {
                                raw: val.to_string(),
                                kind: "xmlid",
                                file: rel.clone(),
                                line,
                            });
                        }
                    }
                }
                "report" | "act_window" | "function" | "delete" => {
                    if let Some(id) = node
                        .attribute("id")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        extra_xmlids.push(qualify_id(mod_name, id));
                    }
                    if let Some(m) = node
                        .attribute("model")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        refs.push(ExtractedRef {
                            raw: m.to_string(),
                            kind: "model",
                            file: rel.clone(),
                            line,
                        });
                    }
                }
                "field" => {
                    if let Some(r) = node
                        .attribute("ref")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        refs.push(ExtractedRef {
                            raw: r.to_string(),
                            kind: "xmlid",
                            file: rel.clone(),
                            line,
                        });
                    }
                }
                "t" => {
                    if let Some(tc) = node
                        .attribute("t-call")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        let kind = if is_dynamic_qweb_ref(tc) {
                            "dynamic"
                        } else {
                            "xmlid"
                        };
                        refs.push(ExtractedRef {
                            raw: tc.to_string(),
                            kind,
                            file: rel.clone(),
                            line,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    ModuleXmlScan {
        defs,
        extra_xmlids,
        refs,
        parse_errors,
    }
}

fn collect_xpaths_and_tcalls(
    root: Node<'_, '_>,
    doc: &Document<'_>,
    mod_name: &str,
    xpaths: &mut Vec<XpathOp>,
    t_calls: &mut Vec<String>,
) {
    for node in root.descendants().filter(|n| n.is_element() && n != &root) {
        let tag = node.tag_name().name();
        let line = doc.text_pos_at(node.range().start).row as usize;
        if tag == "xpath" {
            let expr = node.attribute("expr").unwrap_or("").to_string();
            let position = node.attribute("position").unwrap_or("inside").to_string();
            xpaths.push(XpathOp {
                expr,
                position,
                line,
            });
        } else if let Some(pos) = node.attribute("position") {
            let name_attr = node
                .attribute("name")
                .map(|n| format!("@{n}"))
                .unwrap_or_default();
            xpaths.push(XpathOp {
                expr: format!("<{tag} {name_attr}>"),
                position: pos.to_string(),
                line,
            });
        }
        if tag == "t" {
            if let Some(tc) = node
                .attribute("t-call")
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if is_dynamic_qweb_ref(tc) {
                    t_calls.push(format!("<dynamic:{tc}>"));
                } else {
                    t_calls.push(qualify_id(mod_name, tc));
                }
            }
        }
    }
}

fn qualify_id(module: &str, raw: &str) -> String {
    if raw.contains('.') {
        raw.to_string()
    } else {
        format!("{module}.{raw}")
    }
}

fn extract_group_refs(raw: &str, rel: &str, line: usize, refs: &mut Vec<ExtractedRef>) {
    for tok in raw.split(',') {
        let g = tok.trim().trim_start_matches(['!', '-']);
        if g.is_empty() || is_dynamic_qweb_ref(g) {
            continue;
        }
        if !g
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        {
            continue;
        }
        refs.push(ExtractedRef {
            raw: g.to_string(),
            kind: "xmlid",
            file: rel.to_string(),
            line,
        });
    }
}

fn is_dynamic_qweb_ref(raw: &str) -> bool {
    raw.contains('{')
        || raw.contains('(')
        || raw.contains(' ')
        || raw.contains('\'')
        || raw.contains('"')
        || raw.contains('+')
}

pub fn inspect_xml_chain(
    graph: &ModuleGraph,
    xmlid_input: &str,
    scope_module: Option<&str>,
) -> Result<XmlChainReport, String> {
    let qualified_query = if xmlid_input.contains('.') {
        xmlid_input.to_string()
    } else if let Some(m) = scope_module {
        format!("{m}.{xmlid_input}")
    } else {
        return Err(format!(
            "xmlid '{xmlid_input}' must be qualified as module.xmlid (or pass --module)"
        ));
    };

    let module_names: Vec<String> = if let Some(scope) = scope_module {
        graph
            .deps_report(scope)?
            .search_universe
            .into_iter()
            .map(|m| m.name)
            .collect()
    } else if let Some((owner_mod, _)) = qualified_query.split_once('.') {
        if graph.modules.contains_key(owner_mod) {
            graph
                .deps_report(owner_mod)?
                .search_universe
                .into_iter()
                .map(|m| m.name)
                .collect()
        } else {
            graph.load_order.clone()
        }
    } else {
        graph.load_order.clone()
    };

    let scans: Vec<ModuleXmlScan> = module_names
        .par_iter()
        .filter_map(|name| {
            let info = graph.modules.get(name)?;
            Some(scan_module_xml(
                &info.name,
                &info.path,
                &info.manifest.data,
                &info.manifest.demo,
            ))
        })
        .collect();

    let mut by_xmlid: BTreeMap<String, XmlDef> = BTreeMap::new();
    let mut children_map: BTreeMap<String, Vec<XmlDef>> = BTreeMap::new();
    let mut t_calls_in_map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for scan in scans {
        for mut def in scan.defs {
            def.is_local = graph.is_local_module(&def.module);
            def.path = graph.resolve_file_path(&def.module, &def.file);
            if let Some(ref parent) = def.inherit_id {
                children_map
                    .entry(parent.clone())
                    .or_default()
                    .push(def.clone());
            }
            for call in &def.t_calls {
                if !call.starts_with("<dynamic:") {
                    t_calls_in_map
                        .entry(call.clone())
                        .or_default()
                        .insert(def.xmlid.clone());
                }
            }
            by_xmlid.entry(def.xmlid.clone()).or_insert(def);
        }
    }

    let Some(target) = by_xmlid.get(&qualified_query).cloned() else {
        return Ok(XmlChainReport {
            query: qualified_query,
            found: false,
            scope_module: scope_module.map(String::from),
            modules_scanned: module_names.len(),
            ancestors: Vec::new(),
            target: None,
            descendants: Vec::new(),
            t_calls_out: Vec::new(),
            t_calls_in: Vec::new(),
        });
    };

    // Walk ancestors upward (cycle-safe)
    let mut ancestors = Vec::new();
    let mut seen_anc = BTreeSet::new();
    seen_anc.insert(target.xmlid.clone());
    let mut cur_parent = target.inherit_id.clone();
    while let Some(pid) = cur_parent {
        if !seen_anc.insert(pid.clone()) {
            break;
        }
        if let Some(pdef) = by_xmlid.get(&pid) {
            ancestors.push(pdef.clone());
            cur_parent = pdef.inherit_id.clone();
        } else {
            break;
        }
    }
    ancestors.reverse();

    let mut seen_desc = BTreeSet::new();
    seen_desc.insert(target.xmlid.clone());
    let descendants = build_descendant_tree(&target.xmlid, &children_map, graph, &mut seen_desc);

    let mut t_calls_out = target.t_calls.clone();
    t_calls_out.sort();
    t_calls_out.dedup();
    let t_calls_in: Vec<String> = t_calls_in_map
        .get(&target.xmlid)
        .map(|s| s.iter().cloned().collect())
        .unwrap_or_default();

    Ok(XmlChainReport {
        query: qualified_query,
        found: true,
        scope_module: scope_module.map(String::from),
        modules_scanned: module_names.len(),
        ancestors,
        target: Some(target),
        descendants,
        t_calls_out,
        t_calls_in,
    })
}

fn build_descendant_tree(
    parent_id: &str,
    children_map: &BTreeMap<String, Vec<XmlDef>>,
    graph: &ModuleGraph,
    seen: &mut BTreeSet<String>,
) -> Vec<XmlTreeNode> {
    let Some(mut kids) = children_map.get(parent_id).cloned() else {
        return Vec::new();
    };
    kids.sort_by_key(|d| {
        (
            graph
                .order_index
                .get(&d.module)
                .copied()
                .unwrap_or(usize::MAX),
            d.priority,
            d.file.clone(),
            d.line,
        )
    });

    let mut out = Vec::new();
    for kid in kids {
        if !seen.insert(kid.xmlid.clone()) {
            continue;
        }
        let sub = build_descendant_tree(&kid.xmlid, children_map, graph, seen);
        out.push(XmlTreeNode {
            xmlid: kid.xmlid,
            module: kid.module,
            is_local: kid.is_local,
            kind: kid.kind,
            priority: kid.priority,
            mode: kid.mode,
            path: kid.path,
            file: kid.file,
            line: kid.line,
            xpaths: kid.xpaths,
            children: sub,
        });
    }
    out
}

pub fn verify_refs(graph: &ModuleGraph, module_name: &str) -> Result<VerifyRefsReport, String> {
    verify_refs_with_models(graph, module_name, None)
}

pub fn verify_refs_with_models(
    graph: &ModuleGraph,
    module_name: &str,
    precomputed_models: Option<&BTreeSet<String>>,
) -> Result<VerifyRefsReport, String> {
    let info = graph
        .modules
        .get(module_name)
        .ok_or_else(|| format!("module '{module_name}' not found in resolved addons_path"))?;

    let target_scan = scan_module_xml(
        &info.name,
        &info.path,
        &info.manifest.data,
        &info.manifest.demo,
    );

    let deps_closure = graph.transitive_depends_set(module_name);
    let phase1_modules: Vec<String> = deps_closure.iter().cloned().collect();

    // Phase 1 (fast path): index only transitive dependency closure (including self and base).
    let mut xmlid_owners = index_xmlids_for_modules(graph, &phase1_modules);
    let mut known_models = match precomputed_models {
        Some(models) => models.clone(),
        None => collect_all_model_names(graph, &phase1_modules),
    };
    let mut models_by_xml_suffix: BTreeSet<String> = known_models
        .iter()
        .map(|m| format!("model_{}", m.replace('.', "_")))
        .collect();

    let mut refs_checked = 0usize;
    let mut models_checked = 0usize;
    let mut dynamic_refs = Vec::new();
    let mut unresolved_xmlids: Vec<ExtractedRef> = Vec::new();
    let mut unresolved_models: Vec<ExtractedRef> = Vec::new();

    for r in target_scan.refs {
        match r.kind {
            "dynamic" => {
                let path = graph.resolve_file_path(module_name, &r.file);
                dynamic_refs.push(RefFinding {
                    ref_value: r.raw,
                    kind: "dynamic_ref".to_string(),
                    path,
                    file: r.file,
                    line: r.line,
                    detail: "non-static QWeb expression (skipped)".to_string(),
                });
            }
            "model" => {
                models_checked += 1;
                if !known_models.contains(&r.raw) {
                    unresolved_models.push(r);
                }
            }
            "xmlid" => {
                refs_checked += 1;
                let qualified = qualify_id(module_name, &r.raw);
                let (_, short_id) = qualified
                    .split_once('.')
                    .unwrap_or((module_name, qualified.as_str()));
                if (short_id.starts_with("model_") && models_by_xml_suffix.contains(short_id))
                    || xmlid_owners.contains_key(&qualified)
                {
                    continue;
                }
                unresolved_xmlids.push(r);
            }
            _ => {}
        }
    }

    let mut missing_refs = Vec::new();
    let mut undeclared_dependencies = Vec::new();
    let mut phase2_scanned = false;
    let mut modules_scanned = phase1_modules.len();

    // Phase 2 (lazy fallback): only scan the rest of active addons_path if anything stayed unresolved.
    if !unresolved_xmlids.is_empty() || !unresolved_models.is_empty() {
        let rest_modules: Vec<String> = graph
            .load_order
            .iter()
            .filter(|n| !deps_closure.contains(*n))
            .cloned()
            .collect();
        if !rest_modules.is_empty() {
            phase2_scanned = true;
            modules_scanned += rest_modules.len();
            if !unresolved_xmlids.is_empty() {
                for (k, v) in index_xmlids_for_modules(graph, &rest_modules) {
                    xmlid_owners.entry(k).or_insert(v);
                }
            }
            if !unresolved_models.is_empty()
                || unresolved_xmlids.iter().any(|r| r.raw.contains("model_"))
            {
                let extra_models = collect_all_model_names(graph, &rest_modules);
                for m in extra_models {
                    models_by_xml_suffix.insert(format!("model_{}", m.replace('.', "_")));
                    known_models.insert(m);
                }
            }
        }

        for r in unresolved_models {
            if !known_models.contains(&r.raw) {
                let path = graph.resolve_file_path(module_name, &r.file);
                missing_refs.push(RefFinding {
                    ref_value: r.raw,
                    kind: "missing_model".to_string(),
                    path,
                    file: r.file,
                    line: r.line,
                    detail: "model not found in active addons_path".to_string(),
                });
            }
        }

        for r in unresolved_xmlids {
            let qualified = qualify_id(module_name, &r.raw);
            let (owner_mod, short_id) = qualified
                .split_once('.')
                .unwrap_or((module_name, qualified.as_str()));

            if short_id.starts_with("model_") && models_by_xml_suffix.contains(short_id) {
                if owner_mod != module_name
                    && !deps_closure.contains(owner_mod)
                    && owner_mod != "base"
                {
                    let path = graph.resolve_file_path(module_name, &r.file);
                    undeclared_dependencies.push(RefFinding {
                        ref_value: r.raw,
                        kind: "undeclared_dependency".to_string(),
                        path,
                        file: r.file,
                        line: r.line,
                        detail: format!(
                            "target module '{owner_mod}' is not in depends closure of '{module_name}'"
                        ),
                    });
                }
                continue;
            }

            if let Some(found_owner) = xmlid_owners.get(&qualified) {
                if found_owner != module_name
                    && !deps_closure.contains(found_owner)
                    && found_owner != "base"
                {
                    let path = graph.resolve_file_path(module_name, &r.file);
                    undeclared_dependencies.push(RefFinding {
                        ref_value: r.raw,
                        kind: "undeclared_dependency".to_string(),
                        path,
                        file: r.file,
                        line: r.line,
                        detail: format!(
                            "XML ID exists in '{found_owner}', which is not in depends closure of '{module_name}'"
                        ),
                    });
                }
            } else {
                let path = graph.resolve_file_path(module_name, &r.file);
                missing_refs.push(RefFinding {
                    ref_value: r.raw,
                    kind: "missing_ref".to_string(),
                    path,
                    file: r.file,
                    line: r.line,
                    detail: format!("XML ID '{qualified}' not found in active addons_path"),
                });
            }
        }
    }

    let ok = missing_refs.is_empty() && undeclared_dependencies.is_empty();
    Ok(VerifyRefsReport {
        module: module_name.to_string(),
        ok,
        phase2_scanned,
        modules_scanned,
        refs_checked,
        models_checked,
        missing_refs,
        undeclared_dependencies,
        dynamic_refs,
        xml_parse_errors: target_scan.parse_errors,
    })
}

fn index_xmlids_for_modules(
    graph: &ModuleGraph,
    module_names: &[String],
) -> BTreeMap<String, String> {
    let scans: Vec<(String, ModuleXmlScan)> = module_names
        .par_iter()
        .filter_map(|name| {
            let m = graph.modules.get(name)?;
            Some((
                name.clone(),
                scan_module_xml(&m.name, &m.path, &m.manifest.data, &m.manifest.demo),
            ))
        })
        .collect();

    let mut xmlid_owners: BTreeMap<String, String> = BTreeMap::new();
    for (mod_name, scan) in scans {
        for def in scan.defs {
            xmlid_owners
                .entry(def.xmlid)
                .or_insert_with(|| mod_name.clone());
        }
        for xid in scan.extra_xmlids {
            xmlid_owners.entry(xid).or_insert_with(|| mod_name.clone());
        }
    }
    xmlid_owners
}

pub fn render_xml_text(r: &XmlChainReport) -> String {
    let mut lines = Vec::new();
    if !r.found {
        lines.push(format!(
            "XML ID '{}' not found (scanned {} modules)",
            r.query, r.modules_scanned
        ));
        return lines.join("\n");
    }
    lines.push(format!(
        "XML Chain: {} (scanned {} modules)",
        r.query, r.modules_scanned
    ));
    if !r.ancestors.is_empty() {
        lines.push("Ancestors:".to_string());
        for a in &r.ancestors {
            let local_tag = if a.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  ^ {} [{} p={}]{local_tag} ({}:{})",
                a.xmlid, a.kind, a.priority, a.path, a.line
            ));
        }
    }
    if let Some(ref t) = r.target {
        let local_tag = if t.is_local { " [local]" } else { "" };
        lines.push(format!(
            "Target: {} [{} p={}]{local_tag} ({}:{})",
            t.xmlid, t.kind, t.priority, t.path, t.line
        ));
        for xp in &t.xpaths {
            lines.push(format!(
                "  - xpath [{}] {} (L{})",
                xp.position, xp.expr, xp.line
            ));
        }
    }
    if !r.descendants.is_empty() {
        lines.push("Descendants:".to_string());
        for d in &r.descendants {
            render_tree_node(d, 1, &mut lines);
        }
    }
    if !r.t_calls_out.is_empty() {
        lines.push(format!("t-call out: {}", r.t_calls_out.join(", ")));
    }
    if !r.t_calls_in.is_empty() {
        lines.push(format!("t-call in: {}", r.t_calls_in.join(", ")));
    }
    lines.join("\n")
}

fn render_tree_node(node: &XmlTreeNode, depth: usize, lines: &mut Vec<String>) {
    let pad = "  ".repeat(depth);
    let local_tag = if node.is_local { " [local]" } else { "" };
    lines.push(format!(
        "{pad}v {} [{} p={}]{local_tag} ({}:{})",
        node.xmlid, node.kind, node.priority, node.path, node.line
    ));
    for xp in &node.xpaths {
        lines.push(format!(
            "{pad}  - xpath [{}] {} (L{})",
            xp.position, xp.expr, xp.line
        ));
    }
    for ch in &node.children {
        render_tree_node(ch, depth + 1, lines);
    }
}

fn prune_tree_to_local(nodes: Vec<XmlTreeNode>) -> Vec<XmlTreeNode> {
    nodes
        .into_iter()
        .filter_map(|mut node| {
            node.children = prune_tree_to_local(node.children);
            if node.is_local || !node.children.is_empty() {
                Some(node)
            } else {
                None
            }
        })
        .collect()
}

pub fn inspect_model_views(
    graph: &ModuleGraph,
    model: &str,
    scope_module: Option<&str>,
    only_local: bool,
) -> Result<ModelViewsReport, String> {
    let module_names: Vec<String> = if let Some(scope) = scope_module {
        graph
            .deps_report(scope)?
            .search_universe
            .into_iter()
            .map(|m| m.name)
            .collect()
    } else {
        graph.load_order.clone()
    };

    let scans: Vec<ModuleXmlScan> = module_names
        .par_iter()
        .filter_map(|name| {
            let info = graph.modules.get(name)?;
            Some(scan_module_xml(
                &info.name,
                &info.path,
                &info.manifest.data,
                &info.manifest.demo,
            ))
        })
        .collect();

    let mut by_xmlid: BTreeMap<String, XmlDef> = BTreeMap::new();
    let mut children_map: BTreeMap<String, Vec<XmlDef>> = BTreeMap::new();
    for scan in scans {
        for mut def in scan.defs {
            def.is_local = graph.is_local_module(&def.module);
            def.path = graph.resolve_file_path(&def.module, &def.file);
            if let Some(ref parent) = def.inherit_id {
                children_map
                    .entry(parent.clone())
                    .or_default()
                    .push(def.clone());
            }
            by_xmlid.entry(def.xmlid.clone()).or_insert(def);
        }
    }

    let mut base_views: Vec<XmlDef> = by_xmlid
        .values()
        .filter(|d| {
            d.kind == "view"
                && d.target_model.as_deref() == Some(model)
                && (d.inherit_id.is_none() || d.mode.as_deref() == Some("primary"))
        })
        .cloned()
        .collect();

    base_views.sort_by_key(|d| {
        (
            graph
                .order_index
                .get(&d.module)
                .copied()
                .unwrap_or(usize::MAX),
            d.priority,
            d.file.clone(),
            d.line,
        )
    });

    let mut by_type: BTreeMap<String, Vec<ModelViewEntry>> = BTreeMap::new();
    let mut covered_ids: BTreeSet<String> = BTreeSet::new();
    for bv in &base_views {
        covered_ids.insert(bv.xmlid.clone());
        let mut seen = BTreeSet::new();
        seen.insert(bv.xmlid.clone());
        let extensions = build_descendant_tree(&bv.xmlid, &children_map, graph, &mut seen);
        covered_ids.extend(seen);
        let vtype = bv
            .view_type
            .clone()
            .unwrap_or_else(|| "unknown".to_string());
        by_type.entry(vtype).or_default().push(ModelViewEntry {
            xmlid: bv.xmlid.clone(),
            module: bv.module.clone(),
            is_local: bv.is_local,
            priority: bv.priority,
            mode: bv.mode.clone(),
            path: bv.path.clone(),
            file: bv.file.clone(),
            line: bv.line,
            extensions,
        });
    }

    let mut orphan_extensions: Vec<XmlDef> = by_xmlid
        .values()
        .filter(|d| {
            d.kind == "view"
                && d.target_model.as_deref() == Some(model)
                && !covered_ids.contains(&d.xmlid)
        })
        .cloned()
        .collect();
    orphan_extensions.sort_by_key(|d| {
        (
            graph
                .order_index
                .get(&d.module)
                .copied()
                .unwrap_or(usize::MAX),
            d.priority,
            d.file.clone(),
            d.line,
        )
    });

    if only_local {
        for entries in by_type.values_mut() {
            let kept: Vec<ModelViewEntry> = entries
                .drain(..)
                .filter_map(|mut entry| {
                    entry.extensions = prune_tree_to_local(entry.extensions);
                    if entry.is_local || !entry.extensions.is_empty() {
                        Some(entry)
                    } else {
                        None
                    }
                })
                .collect();
            *entries = kept;
        }
        by_type.retain(|_, entries| !entries.is_empty());
        orphan_extensions.retain(|d| d.is_local);
    }

    let base_views_count = by_type.values().map(Vec::len).sum();

    Ok(ModelViewsReport {
        model: model.to_string(),
        scope_module: scope_module.map(String::from),
        only_local,
        modules_scanned: module_names.len(),
        base_views_count,
        by_type,
        orphan_extensions,
    })
}

pub fn render_views_text(r: &ModelViewsReport) -> String {
    let mut lines = Vec::new();
    let scope = r
        .scope_module
        .as_deref()
        .map(|s| format!(" (scope: {s})"))
        .unwrap_or_default();
    let local_note = if r.only_local { " [only-local]" } else { "" };
    lines.push(format!(
        "Views for {}{scope}{local_note} | scanned {} modules | {} base view(s)",
        r.model, r.modules_scanned, r.base_views_count
    ));
    for (vtype, entries) in &r.by_type {
        lines.push(format!("\n[{vtype}] ({})", entries.len()));
        for e in entries {
            let local_tag = if e.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  * {} [p={}]{local_tag} ({}:{})",
                e.xmlid, e.priority, e.path, e.line
            ));
            for ext in &e.extensions {
                render_tree_node(ext, 2, &mut lines);
            }
        }
    }
    if !r.orphan_extensions.is_empty() {
        lines.push(format!(
            "\nOrphan extensions ({}):",
            r.orphan_extensions.len()
        ));
        for o in &r.orphan_extensions {
            let local_tag = if o.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - {}{local_tag} -> {} ({}:{})",
                o.xmlid,
                o.inherit_id.as_deref().unwrap_or("?"),
                o.path,
                o.line
            ));
        }
    }
    lines.join("\n")
}

pub fn render_verify_refs_text(r: &VerifyRefsReport) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "verify-refs {}: {} (scanned={}, phase2={}, refs={}, models={}, missing={}, undeclared_deps={}, dynamic={})",
        r.module,
        if r.ok { "OK" } else { "FAILED" },
        r.modules_scanned,
        r.phase2_scanned,
        r.refs_checked,
        r.models_checked,
        r.missing_refs.len(),
        r.undeclared_dependencies.len(),
        r.dynamic_refs.len()
    ));
    if !r.missing_refs.is_empty() {
        lines.push("Missing references:".to_string());
        for f in &r.missing_refs {
            lines.push(format!(
                "  - [{}] {} ({}:{}) — {}",
                f.kind, f.ref_value, f.path, f.line, f.detail
            ));
        }
    }
    if !r.undeclared_dependencies.is_empty() {
        lines.push("Undeclared dependencies:".to_string());
        for f in &r.undeclared_dependencies {
            lines.push(format!(
                "  - {} ({}:{}) — {}",
                f.ref_value, f.path, f.line, f.detail
            ));
        }
    }
    if !r.xml_parse_errors.is_empty() {
        lines.push("XML parse errors:".to_string());
        for e in &r.xml_parse_errors {
            lines.push(format!("  - {e}"));
        }
    }
    lines.join("\n")
}
