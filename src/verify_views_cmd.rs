use crate::graph::ModuleGraph;
use crate::model_cmd::{collect_model_schemas, resolve_effective_fields, ModelSchema};
use rayon::prelude::*;
use roxmltree::{Document, Node};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

#[derive(Debug, Clone, Serialize)]
pub struct ViewFinding {
    pub view_xmlid: String,
    pub model: String,
    pub kind: String,
    pub target: String,
    pub path: String,
    pub file: String,
    pub line: usize,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VerifyViewsReport {
    pub module: String,
    pub ok: bool,
    pub modules_scanned: usize,
    pub views_checked: usize,
    pub fields_checked: usize,
    pub xpaths_checked: usize,
    pub xpaths_skipped_complex: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing_fields: Vec<ViewFinding>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing_xpath_targets: Vec<ViewFinding>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

struct ScannedView {
    xmlid: String,
    explicit_model: Option<String>,
    inherit_id: Option<String>,
    is_qweb: bool,
    nodes: BTreeSet<(String, String)>,
}

type NodeSet = BTreeSet<(String, String)>;
type FieldCache = BTreeMap<String, Option<BTreeMap<String, Option<String>>>>;

const CHECKED_XPATH_TAGS: &[&str] = &[
    "field", "page", "button", "group", "filter", "notebook", "sheet", "header", "footer", "div",
];

const CHECKED_SHORTHAND_TAGS: &[&str] = &["field", "page", "button", "group", "filter", "notebook"];

fn qualify(module: &str, raw: &str) -> String {
    if raw.contains('.') {
        raw.to_string()
    } else {
        format!("{module}.{raw}")
    }
}

fn scan_module_views(graph: &ModuleGraph, mod_name: &str) -> Vec<ScannedView> {
    let Some(info) = graph.modules.get(mod_name) else {
        return Vec::new();
    };
    let mut views = Vec::new();
    for rel in info.manifest.data.iter().chain(info.manifest.demo.iter()) {
        if !rel.ends_with(".xml") {
            continue;
        }
        let full = info.path.join(rel);
        let Ok(text) = fs::read_to_string(&full) else {
            continue;
        };
        if !text.contains("ir.ui.view") {
            continue;
        }
        let Ok(doc) = Document::parse(&text) else {
            continue;
        };

        for rec in doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "record")
        {
            if rec.attribute("model") != Some("ir.ui.view") {
                continue;
            }
            let Some(raw_id) = rec.attribute("id").map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let xmlid = qualify(mod_name, raw_id);
            let mut explicit_model = None;
            let mut inherit_id = None;
            let mut is_qweb = false;
            let mut nodes = BTreeSet::new();

            for ch in rec
                .children()
                .filter(|c| c.is_element() && c.tag_name().name() == "field")
            {
                match ch.attribute("name").unwrap_or("") {
                    "model" => {
                        explicit_model = ch
                            .text()
                            .map(|t| t.trim().to_string())
                            .filter(|s| !s.is_empty());
                    }
                    "inherit_id" => {
                        inherit_id = ch.attribute("ref").map(|r| qualify(mod_name, r.trim()));
                    }
                    "type" => {
                        if ch.text().is_some_and(|t| t.trim() == "qweb") {
                            is_qweb = true;
                        }
                    }
                    "arch" => {
                        if let Some(root_el) = ch.children().find(|c| c.is_element()) {
                            if root_el.tag_name().name() == "t" {
                                is_qweb = true;
                            }
                        }
                        for el in ch.descendants().filter(|n| n.is_element() && n != &ch) {
                            let tag = el.tag_name().name();
                            if tag == "xpath" {
                                continue;
                            }
                            if el.attribute("position") == Some("attributes") {
                                continue;
                            }
                            if let Some(n) = el
                                .attribute("name")
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            {
                                nodes.insert((tag.to_string(), n.to_string()));
                            }
                            if let Some(id) =
                                el.attribute("id").map(str::trim).filter(|s| !s.is_empty())
                            {
                                nodes.insert((tag.to_string(), id.to_string()));
                            }
                        }
                    }
                    _ => {}
                }
            }

            views.push(ScannedView {
                xmlid,
                explicit_model,
                inherit_id,
                is_qweb,
                nodes,
            });
        }
    }
    views
}

fn resolve_view_model(
    xmlid: &str,
    model_map: &BTreeMap<String, String>,
    parent_map: &BTreeMap<String, String>,
) -> Option<String> {
    let mut cur = xmlid;
    let mut seen = BTreeSet::new();
    while seen.insert(cur.to_string()) {
        if let Some(m) = model_map.get(cur) {
            return Some(m.clone());
        }
        cur = parent_map.get(cur)?.as_str();
    }
    None
}

fn extract_simple_xpath_target(expr: &str) -> Option<(String, String)> {
    let e = expr.trim();
    if e.is_empty()
        || e.contains('|')
        || e.contains(" or ")
        || e.contains(" and ")
        || e.contains("hasclass(")
        || e.contains("contains(")
        || e.contains("starts-with(")
        || e.contains("not(")
        || e.contains("::")
        || e.contains("..")
    {
        return None;
    }

    // Grab the trailing step after the last '/' that isn't inside brackets
    let mut bracket_depth = 0usize;
    let mut last_slash = None;
    for (i, ch) in e.char_indices() {
        match ch {
            '[' => bracket_depth += 1,
            ']' => bracket_depth = bracket_depth.saturating_sub(1),
            '/' if bracket_depth == 0 => last_slash = Some(i),
            _ => {}
        }
    }
    let step = match last_slash {
        Some(idx) => &e[idx + 1..],
        None => e,
    }
    .trim();

    // Must be exactly `tag[@name='value']` or `tag[@name="value"]`
    let (tag, rest) = step.split_once('[')?;
    let tag = tag.trim();
    if tag.is_empty() || !tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let inner = rest.strip_suffix(']')?.trim();
    if inner.contains('[') || inner.contains(']') {
        return None;
    }
    let val_part = inner.strip_prefix("@name=")?.trim();
    let val = if let Some(v) = val_part
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
    {
        v
    } else {
        val_part
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))?
    };
    if val.is_empty() || val.contains('\'') || val.contains('"') {
        return None;
    }
    Some((tag.to_string(), val.to_string()))
}

fn extract_xpath_field_hops(expr: &str) -> Vec<String> {
    let mut hops = Vec::new();
    let mut rest = expr;
    while let Some(pos) = rest.find("field[@name=") {
        let after = &rest[pos + "field[@name=".len()..];
        let Some(quote) = after.chars().next().filter(|c| *c == '\'' || *c == '"') else {
            break;
        };
        let after_q = &after[quote.len_utf8()..];
        let Some(end_q) = after_q.find(quote) else {
            break;
        };
        let field_name = &after_q[..end_q];
        let after_pred = after_q[end_q + quote.len_utf8()..].trim_start();
        if let Some(after_brack) = after_pred.strip_prefix(']') {
            // Only treat as a subview context hop if followed by a child step like `/tree`, `/list`, `/form`, `/kanban`
            let trimmed = after_brack.trim_start();
            if let Some(after_slash) = trimmed.strip_prefix('/') {
                if !after_slash.is_empty() {
                    hops.push(field_name.to_string());
                }
            }
            rest = after_brack;
        } else {
            rest = after_q;
        }
    }
    hops
}

fn is_ignored_setting_field(model: &str, fname: &str) -> bool {
    model == "res.config.settings"
        && (fname.starts_with("module_")
            || fname.starts_with("group_")
            || fname.starts_with("default_"))
}

struct CheckCtx<'a> {
    view_xmlid: &'a str,
    root_model: &'a str,
    path: &'a str,
    file: &'a str,
    doc: &'a Document<'a>,
    schemas: &'a BTreeMap<String, ModelSchema>,
    field_cache: &'a mut FieldCache,
    other_nodes: &'a BTreeSet<(String, String)>,
    fields_checked: &'a mut usize,
    xpaths_checked: &'a mut usize,
    xpaths_skipped_complex: &'a mut usize,
    missing_fields: &'a mut Vec<ViewFinding>,
    missing_xpath_targets: &'a mut Vec<ViewFinding>,
}

impl<'a> CheckCtx<'a> {
    fn fields_for(&mut self, model: &str) -> Option<&BTreeMap<String, Option<String>>> {
        if !self.field_cache.contains_key(model) {
            let resolved = resolve_effective_fields(self.schemas, model);
            self.field_cache.insert(model.to_string(), resolved);
        }
        self.field_cache.get(model).and_then(|o| o.as_ref())
    }
}

fn walk_arch_node(node: Node<'_, '_>, current_model: &str, ctx: &mut CheckCtx<'_>) {
    let tag = node.tag_name().name();
    if tag == "templates" {
        return;
    }
    let line = ctx.doc.text_pos_at(node.range().start).row as usize;

    if tag == "xpath" {
        let expr = node.attribute("expr").unwrap_or("").trim();
        let position = node.attribute("position").unwrap_or("inside");

        if let Some((target_tag, target_name)) = extract_simple_xpath_target(expr) {
            if CHECKED_XPATH_TAGS.contains(&target_tag.as_str()) {
                *ctx.xpaths_checked += 1;
                if !ctx
                    .other_nodes
                    .contains(&(target_tag.clone(), target_name.clone()))
                {
                    ctx.missing_xpath_targets.push(ViewFinding {
                        view_xmlid: ctx.view_xmlid.to_string(),
                        model: ctx.root_model.to_string(),
                        kind: "missing_xpath_target".to_string(),
                        target: expr.to_string(),
                        path: ctx.path.to_string(),
                        file: ctx.file.to_string(),
                        line,
                        detail: format!(
                            "<{target_tag} name=\"{target_name}\"> not found in dependency views for '{current_model}'"
                        ),
                    });
                }
            } else {
                *ctx.xpaths_skipped_complex += 1;
            }
        } else {
            *ctx.xpaths_skipped_complex += 1;
        }

        // Determine context model for children inside <xpath>
        let hops = extract_xpath_field_hops(expr);
        let mut child_model: Option<String> = Some(current_model.to_string());
        for hop in hops {
            let Some(ref cm) = child_model else { break };
            let next = ctx
                .fields_for(cm)
                .and_then(|fm| fm.get(&hop))
                .and_then(|opt| opt.clone());
            child_model = next;
        }
        // If `position="inside"` targets a `<field name='rel'>` directly without a trailing slash,
        // descend into that field's comodel if it is relational.
        if position == "inside" {
            if let Some((target_tag, target_name)) = extract_simple_xpath_target(expr) {
                if target_tag == "field" {
                    if let Some(ref cm) = child_model {
                        if let Some(comodel) = ctx
                            .fields_for(cm)
                            .and_then(|fm| fm.get(&target_name))
                            .and_then(|opt| opt.clone())
                        {
                            child_model = Some(comodel);
                        }
                    }
                }
            }
        }

        if let Some(cm) = child_model {
            for ch in node.children().filter(|c| c.is_element()) {
                walk_arch_node(ch, &cm, ctx);
            }
        }
        return;
    }

    if let Some(position) = node.attribute("position") {
        if let Some(name) = node
            .attribute("name")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if CHECKED_SHORTHAND_TAGS.contains(&tag) {
                *ctx.xpaths_checked += 1;
                if !ctx
                    .other_nodes
                    .contains(&(tag.to_string(), name.to_string()))
                {
                    ctx.missing_xpath_targets.push(ViewFinding {
                        view_xmlid: ctx.view_xmlid.to_string(),
                        model: ctx.root_model.to_string(),
                        kind: "missing_xpath_target".to_string(),
                        target: format!("<{tag} @{name}>"),
                        path: ctx.path.to_string(),
                        file: ctx.file.to_string(),
                        line,
                        detail: format!(
                            "<{tag} name=\"{name}\" position=\"{position}\"> not found in dependency views for '{current_model}'"
                        ),
                    });
                }
            }
            if tag == "field" && !is_ignored_setting_field(current_model, name) {
                let exists = ctx
                    .fields_for(current_model)
                    .map(|fmap| fmap.contains_key(name));
                if let Some(found) = exists {
                    *ctx.fields_checked += 1;
                    if !found {
                        ctx.missing_fields.push(ViewFinding {
                            view_xmlid: ctx.view_xmlid.to_string(),
                            model: current_model.to_string(),
                            kind: "missing_field".to_string(),
                            target: name.to_string(),
                            path: ctx.path.to_string(),
                            file: ctx.file.to_string(),
                            line,
                            detail: format!("field '{name}' not found on model '{current_model}'"),
                        });
                    }
                }
            }
        }
        let child_model = if tag == "field" && position == "inside" {
            node.attribute("name")
                .map(str::trim)
                .and_then(|fname| {
                    ctx.fields_for(current_model)
                        .and_then(|fm| fm.get(fname))
                        .and_then(|opt| opt.clone())
                })
                .unwrap_or_else(|| current_model.to_string())
        } else {
            current_model.to_string()
        };
        for ch in node.children().filter(|c| c.is_element()) {
            walk_arch_node(ch, &child_model, ctx);
        }
        return;
    }

    if tag == "field" {
        if let Some(fname) = node
            .attribute("name")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !is_ignored_setting_field(current_model, fname) {
                let exists = ctx
                    .fields_for(current_model)
                    .map(|fmap| fmap.contains_key(fname));
                if let Some(found) = exists {
                    *ctx.fields_checked += 1;
                    if !found {
                        ctx.missing_fields.push(ViewFinding {
                            view_xmlid: ctx.view_xmlid.to_string(),
                            model: current_model.to_string(),
                            kind: "missing_field".to_string(),
                            target: fname.to_string(),
                            path: ctx.path.to_string(),
                            file: ctx.file.to_string(),
                            line,
                            detail: format!("field '{fname}' not found on model '{current_model}'"),
                        });
                    }
                }
            }
            let has_el_children = node.children().any(|c| c.is_element());
            if has_el_children {
                let comodel = ctx
                    .fields_for(current_model)
                    .and_then(|fm| fm.get(fname))
                    .and_then(|opt| opt.clone());
                if let Some(cm) = comodel {
                    for ch in node.children().filter(|c| c.is_element()) {
                        walk_arch_node(ch, &cm, ctx);
                    }
                }
                return;
            }
        }
    }

    for ch in node.children().filter(|c| c.is_element()) {
        walk_arch_node(ch, current_model, ctx);
    }
}

pub fn verify_views(graph: &ModuleGraph, module_name: &str) -> Result<VerifyViewsReport, String> {
    verify_views_with_schemas(graph, module_name, None)
}

pub fn verify_views_with_schemas(
    graph: &ModuleGraph,
    module_name: &str,
    precomputed_schemas: Option<&BTreeMap<String, ModelSchema>>,
) -> Result<VerifyViewsReport, String> {
    let info = graph
        .modules
        .get(module_name)
        .ok_or_else(|| format!("module '{module_name}' not found in resolved addons_path"))?;

    let deps_closure: Vec<String> = graph
        .transitive_depends_set(module_name)
        .into_iter()
        .collect();

    let owned_schemas;
    let schemas = match precomputed_schemas {
        Some(s) => s,
        None => {
            owned_schemas = collect_model_schemas(graph, &deps_closure);
            &owned_schemas
        }
    };

    let all_views: Vec<ScannedView> = deps_closure
        .par_iter()
        .flat_map(|m| scan_module_views(graph, m))
        .collect();

    let mut model_map: BTreeMap<String, String> = BTreeMap::new();
    let mut parent_map: BTreeMap<String, String> = BTreeMap::new();
    for v in &all_views {
        if let Some(ref m) = v.explicit_model {
            model_map.insert(v.xmlid.clone(), m.clone());
        }
        if let Some(ref p) = v.inherit_id {
            parent_map.insert(v.xmlid.clone(), p.clone());
        }
    }

    // Build per-model map of view_xmlid -> node set across deps closure
    let mut nodes_by_model: BTreeMap<String, Vec<(String, NodeSet)>> = BTreeMap::new();
    for v in &all_views {
        if v.is_qweb {
            continue;
        }
        if let Some(m) = resolve_view_model(&v.xmlid, &model_map, &parent_map) {
            nodes_by_model
                .entry(m)
                .or_default()
                .push((v.xmlid.clone(), v.nodes.clone()));
        }
    }

    let mut views_checked = 0usize;
    let mut fields_checked = 0usize;
    let mut xpaths_checked = 0usize;
    let mut xpaths_skipped_complex = 0usize;
    let mut missing_fields = Vec::new();
    let mut missing_xpath_targets = Vec::new();
    let mut warnings = Vec::new();
    let mut field_cache: FieldCache = BTreeMap::new();

    for rel in info.manifest.data.iter().chain(info.manifest.demo.iter()) {
        if !rel.ends_with(".xml") {
            continue;
        }
        let full = info.path.join(rel);
        let Ok(text) = fs::read_to_string(&full) else {
            continue;
        };
        if !text.contains("ir.ui.view") {
            continue;
        }
        let Ok(doc) = Document::parse(&text) else {
            continue;
        };
        let canon_path = graph.resolve_file_path(module_name, rel);

        for rec in doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "record")
        {
            if rec.attribute("model") != Some("ir.ui.view") {
                continue;
            }
            let Some(raw_id) = rec.attribute("id").map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let xmlid = qualify(module_name, raw_id);
            let mut is_qweb = false;
            let mut arch_node = None;

            for ch in rec
                .children()
                .filter(|c| c.is_element() && c.tag_name().name() == "field")
            {
                match ch.attribute("name").unwrap_or("") {
                    "type" => {
                        if ch.text().is_some_and(|t| t.trim() == "qweb") {
                            is_qweb = true;
                        }
                    }
                    "arch" => {
                        if let Some(root_el) = ch.children().find(|c| c.is_element()) {
                            if root_el.tag_name().name() == "t" {
                                is_qweb = true;
                            }
                        }
                        arch_node = Some(ch);
                    }
                    _ => {}
                }
            }
            if is_qweb {
                continue;
            }
            let Some(arch) = arch_node else {
                continue;
            };
            let Some(view_model) = resolve_view_model(&xmlid, &model_map, &parent_map) else {
                warnings.push(format!("{xmlid}: could not resolve target model"));
                continue;
            };

            let mut ancestor_models: BTreeSet<String> = BTreeSet::new();
            ancestor_models.insert(view_model.clone());
            let mut cur_id = Some(xmlid.clone());
            let mut seen_ids = BTreeSet::new();
            while let Some(cid) = cur_id {
                if !seen_ids.insert(cid.clone()) {
                    break;
                }
                if let Some(m) = model_map.get(&cid) {
                    ancestor_models.insert(m.clone());
                }
                cur_id = parent_map.get(&cid).cloned();
            }

            let mut other_nodes: BTreeSet<(String, String)> = BTreeSet::new();
            for am in &ancestor_models {
                if let Some(list) = nodes_by_model.get(am) {
                    for (vid, nset) in list {
                        if vid != &xmlid {
                            other_nodes.extend(nset.iter().cloned());
                        }
                    }
                }
            }

            views_checked += 1;
            let mut ctx = CheckCtx {
                view_xmlid: &xmlid,
                root_model: &view_model,
                path: &canon_path,
                file: rel,
                doc: &doc,
                schemas,
                field_cache: &mut field_cache,
                other_nodes: &other_nodes,
                fields_checked: &mut fields_checked,
                xpaths_checked: &mut xpaths_checked,
                xpaths_skipped_complex: &mut xpaths_skipped_complex,
                missing_fields: &mut missing_fields,
                missing_xpath_targets: &mut missing_xpath_targets,
            };

            for ch in arch.children().filter(|c| c.is_element()) {
                walk_arch_node(ch, &view_model, &mut ctx);
            }
        }
    }

    let ok = missing_fields.is_empty() && missing_xpath_targets.is_empty();
    Ok(VerifyViewsReport {
        module: module_name.to_string(),
        ok,
        modules_scanned: deps_closure.len(),
        views_checked,
        fields_checked,
        xpaths_checked,
        xpaths_skipped_complex,
        missing_fields,
        missing_xpath_targets,
        warnings,
    })
}

pub fn render_verify_views_text(r: &VerifyViewsReport) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "verify-views {}: {} (scanned={}, views={}, fields={}, xpaths={}, complex_skipped={}, missing_fields={}, missing_xpaths={})",
        r.module,
        if r.ok { "OK" } else { "FAILED" },
        r.modules_scanned,
        r.views_checked,
        r.fields_checked,
        r.xpaths_checked,
        r.xpaths_skipped_complex,
        r.missing_fields.len(),
        r.missing_xpath_targets.len()
    ));
    if !r.missing_fields.is_empty() {
        lines.push("Missing fields:".to_string());
        for f in &r.missing_fields {
            lines.push(format!(
                "  - [{}] {} ({}:{}) — {}",
                f.view_xmlid, f.target, f.path, f.line, f.detail
            ));
        }
    }
    if !r.missing_xpath_targets.is_empty() {
        lines.push("Missing xpath targets:".to_string());
        for f in &r.missing_xpath_targets {
            lines.push(format!(
                "  - [{}] {} ({}:{}) — {}",
                f.view_xmlid, f.target, f.path, f.line, f.detail
            ));
        }
    }
    if !r.warnings.is_empty() {
        lines.push("Warnings:".to_string());
        for w in &r.warnings {
            lines.push(format!("  - {w}"));
        }
    }
    lines.join("\n")
}
