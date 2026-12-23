use crate::graph::ModuleGraph;
use crate::model_cmd::{
    collect_cross_model_reactives, collect_relational_fields_to_model, inspect_model,
    inspect_model_in_modules, FieldInfo, ModelQuery,
};
use rayon::prelude::*;
use roxmltree::Document;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

#[derive(Debug, Clone, Serialize)]
pub struct FieldOccurrence {
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    pub class_name: String,
    pub kind: String,
    pub info: FieldInfo,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReactiveMethod {
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    pub class_name: String,
    pub name: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub decorators: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FieldViewUsage {
    pub module: String,
    pub is_local: bool,
    pub xmlid: String,
    pub path: String,
    pub file: String,
    pub line: usize,
    pub usage: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CrossModelReactiveMethod {
    pub module: String,
    pub is_local: bool,
    pub model: String,
    pub path: String,
    pub file: String,
    pub line: usize,
    pub class_name: String,
    pub name: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub decorators: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FieldReport {
    pub model: String,
    pub field: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_module: Option<String>,
    pub only_local: bool,
    pub modules_scanned: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub definitions: Vec<FieldOccurrence>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reactive_methods: Vec<ReactiveMethod>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cross_model_reactive_methods: Vec<CrossModelReactiveMethod>,
    pub view_usages_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub view_usages: Vec<FieldViewUsage>,
    pub view_usages_truncated: bool,
}

const VIEW_USAGE_LIMIT: usize = 60;

pub fn split_model_symbol<'a>(target: &'a str, label: &str) -> Result<(&'a str, &'a str), String> {
    let Some((model, sym)) = target.rsplit_once('.') else {
        return Err(format!(
            "'{target}' must be formatted as <model>.<{label}> (e.g. stock.move.subtotal)"
        ));
    };
    if model.is_empty() || sym.is_empty() {
        return Err(format!("'{target}' must be formatted as <model>.<{label}>"));
    }
    Ok((model, sym))
}

pub fn inspect_field(
    graph: &ModuleGraph,
    target: &str,
    scope_module: Option<&str>,
    only_local: bool,
) -> Result<FieldReport, String> {
    let (model, field) = split_model_symbol(target, "field")?;

    let module_names: Vec<String> = if let Some(scope) = scope_module {
        graph
            .deps_report(scope)?
            .search_universe
            .into_iter()
            .map(|m| m.name)
            .collect()
    } else if only_local {
        let local_mods: Vec<String> = graph
            .load_order
            .iter()
            .filter(|m| graph.is_local_module(m))
            .cloned()
            .collect();
        if local_mods.is_empty() {
            return Ok(FieldReport {
                model: model.to_string(),
                field: field.to_string(),
                scope_module: None,
                only_local: true,
                modules_scanned: 0,
                definitions: Vec::new(),
                reactive_methods: Vec::new(),
                cross_model_reactive_methods: Vec::new(),
                view_usages_count: 0,
                view_usages: Vec::new(),
                view_usages_truncated: false,
            });
        }
        let mut closure = BTreeSet::new();
        for m in &local_mods {
            closure.extend(graph.transitive_depends_set(m));
        }
        graph.sort_by_load_order(closure)
    } else {
        graph.load_order.clone()
    };

    let model_report = inspect_model_in_modules(
        graph,
        &ModelQuery {
            model,
            scope_module,
            limit: usize::MAX,
            include_tests: false,
            only_local: false,
        },
        &module_names,
    )?;

    let mut definitions = Vec::new();
    let mut linked_methods: BTreeSet<String> = BTreeSet::new();

    for c in &model_report.contributions {
        for f in &c.fields {
            if f.name == field {
                if let Some(ref m) = f.compute {
                    linked_methods.insert(m.clone());
                }
                if let Some(ref m) = f.inverse {
                    linked_methods.insert(m.clone());
                }
                if let Some(ref m) = f.search {
                    linked_methods.insert(m.clone());
                }
                definitions.push(FieldOccurrence {
                    module: c.module.clone(),
                    is_local: c.is_local,
                    path: c.path.clone(),
                    file: c.file.clone(),
                    line: f.line,
                    class_name: c.class_name.clone(),
                    kind: c.kind.clone(),
                    info: f.clone(),
                });
            }
        }
    }

    let mut reactive_methods = Vec::new();
    for c in &model_report.contributions {
        for m in &c.methods {
            let mut reasons = Vec::new();
            if linked_methods.contains(&m.name) {
                reasons.push("linked_callback".to_string());
            }
            for dep in &m.decorator_targets {
                if dep_references_field(dep, field) {
                    reasons.push(format!("decorator({dep})"));
                }
            }
            if !reasons.is_empty() {
                reasons.sort();
                reasons.dedup();
                reactive_methods.push(ReactiveMethod {
                    module: c.module.clone(),
                    is_local: c.is_local,
                    path: c.path.clone(),
                    file: c.file.clone(),
                    line: m.line,
                    class_name: c.class_name.clone(),
                    name: m.name.clone(),
                    reasons,
                    decorators: m.decorators.clone(),
                });
            }
        }
    }

    let cross_scan_modules: Vec<String> = if only_local {
        module_names
            .iter()
            .filter(|m| graph.is_local_module(m))
            .cloned()
            .collect()
    } else {
        module_names.clone()
    };
    let mut cross_model_reactive_methods: Vec<CrossModelReactiveMethod> =
        if cross_scan_modules.is_empty() {
            Vec::new()
        } else {
            let rel_scan_modules: Vec<String> = if only_local {
                let mut closure = BTreeSet::new();
                for m in &cross_scan_modules {
                    closure.extend(graph.transitive_depends_set(m));
                }
                closure.into_iter().collect()
            } else {
                module_names.clone()
            };
            let rel_fields = collect_relational_fields_to_model(graph, &rel_scan_modules, model);
            collect_cross_model_reactives(graph, &cross_scan_modules, model, field, &rel_fields)
                .into_iter()
                .map(|h| {
                    let is_local = graph.is_local_module(&h.module);
                    let path = graph.resolve_file_path(&h.module, &h.file);
                    CrossModelReactiveMethod {
                        module: h.module,
                        is_local,
                        model: h.model,
                        path,
                        file: h.file,
                        line: h.line,
                        class_name: h.class_name,
                        name: h.name,
                        reasons: h.reasons,
                        decorators: h.decorators,
                    }
                })
                .collect()
        };
    cross_model_reactive_methods.sort_by_key(|m| {
        (
            graph
                .order_index
                .get(&m.module)
                .copied()
                .unwrap_or(usize::MAX),
            m.model.clone(),
            m.file.clone(),
            m.line,
        )
    });

    let mut view_usages = scan_field_view_usages(graph, &module_names, model, field);
    if only_local {
        definitions.retain(|d| d.is_local);
        reactive_methods.retain(|m| m.is_local);
        view_usages.retain(|u| u.is_local);
    }
    view_usages.sort_by_key(|u| {
        (
            graph
                .order_index
                .get(&u.module)
                .copied()
                .unwrap_or(usize::MAX),
            u.file.clone(),
            u.line,
        )
    });
    let view_usages_count = view_usages.len();
    let view_usages_truncated = view_usages_count > VIEW_USAGE_LIMIT;
    if view_usages_truncated {
        view_usages.truncate(VIEW_USAGE_LIMIT);
    }

    Ok(FieldReport {
        model: model.to_string(),
        field: field.to_string(),
        scope_module: scope_module.map(String::from),
        only_local,
        modules_scanned: model_report.modules_scanned,
        definitions,
        reactive_methods,
        cross_model_reactive_methods,
        view_usages_count,
        view_usages,
        view_usages_truncated,
    })
}

fn dep_references_field(dep: &str, field: &str) -> bool {
    dep == field || dep.split('.').any(|seg| seg == field)
}

struct ViewEntry {
    module: String,
    xmlid: String,
    file: String,
    target_model: Option<String>,
    inherit_id: Option<String>,
    kind: String,
    usages: Vec<(usize, String)>,
}

fn scan_field_view_usages(
    graph: &ModuleGraph,
    module_names: &[String],
    target_model: &str,
    field: &str,
) -> Vec<FieldViewUsage> {
    let entries: Vec<ViewEntry> = module_names
        .par_iter()
        .flat_map(|mod_name| {
            let Some(info) = graph.modules.get(mod_name) else {
                return Vec::new();
            };
            let mut local = Vec::new();
            for rel in info.manifest.data.iter().chain(info.manifest.demo.iter()) {
                if !rel.ends_with(".xml") {
                    continue;
                }
                let full = info.path.join(rel);
                if !full.is_file() {
                    continue;
                }
                let Ok(text) = fs::read_to_string(&full) else {
                    continue;
                };
                if !text.contains(field) {
                    continue;
                }
                let Ok(doc) = Document::parse(&text) else {
                    continue;
                };
                local.extend(extract_view_field_usages(mod_name, rel, &doc, field));
            }
            local
        })
        .collect();

    // Build view->model lookup so inherited views without explicit <field name="model"> resolve cleanly
    let mut model_map: BTreeMap<String, String> = BTreeMap::new();
    let mut parent_map: BTreeMap<String, String> = BTreeMap::new();
    for e in &entries {
        if let Some(ref m) = e.target_model {
            model_map.insert(e.xmlid.clone(), m.clone());
        }
        if let Some(ref p) = e.inherit_id {
            parent_map.insert(e.xmlid.clone(), p.clone());
        }
    }

    // Also resolve target models for any ancestor views that didn't mention `field`
    let missing_ancestors: BTreeSet<String> = entries
        .iter()
        .filter(|e| e.kind == "view" && e.target_model.is_none())
        .filter_map(|e| e.inherit_id.clone())
        .filter(|id| !model_map.contains_key(id))
        .collect();
    if !missing_ancestors.is_empty() {
        for (mod_name, xmlid, tm, inh) in scan_view_headers(graph, module_names) {
            let _ = mod_name;
            if let Some(m) = tm {
                model_map.entry(xmlid.clone()).or_insert(m);
            }
            if let Some(p) = inh {
                parent_map.entry(xmlid).or_insert(p);
            }
        }
    }

    let mut out = Vec::new();
    for e in entries {
        let resolved_model = resolve_view_model(&e.xmlid, &model_map, &parent_map);
        let include = if e.kind == "view" {
            resolved_model.as_deref() == Some(target_model)
        } else {
            // QWeb templates do not carry a model field; keep only explicit dotted/field references
            e.usages
                .iter()
                .any(|(_, u)| u.starts_with("t-") || u.contains(&format!(".{field}")))
        };
        if !include {
            continue;
        }
        for (line, usage) in e.usages {
            let is_local = graph.is_local_module(&e.module);
            let path = graph.resolve_file_path(&e.module, &e.file);
            out.push(FieldViewUsage {
                module: e.module.clone(),
                is_local,
                xmlid: e.xmlid.clone(),
                path,
                file: e.file.clone(),
                line,
                usage,
            });
        }
    }
    out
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

fn scan_view_headers(
    graph: &ModuleGraph,
    module_names: &[String],
) -> Vec<(String, String, Option<String>, Option<String>)> {
    module_names
        .par_iter()
        .flat_map(|mod_name| {
            let Some(info) = graph.modules.get(mod_name) else {
                return Vec::new();
            };
            let mut headers = Vec::new();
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
                    let Some(id) = rec.attribute("id").map(str::trim).filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    let xmlid = qualify(mod_name, id);
                    let mut tm = None;
                    let mut inh = None;
                    for ch in rec
                        .children()
                        .filter(|c| c.is_element() && c.tag_name().name() == "field")
                    {
                        match ch.attribute("name") {
                            Some("model") => {
                                tm = ch
                                    .text()
                                    .map(|t| t.trim().to_string())
                                    .filter(|s| !s.is_empty())
                            }
                            Some("inherit_id") => {
                                inh = ch.attribute("ref").map(|r| qualify(mod_name, r.trim()))
                            }
                            _ => {}
                        }
                    }
                    headers.push((mod_name.clone(), xmlid, tm, inh));
                }
            }
            headers
        })
        .collect()
}

fn extract_view_field_usages(
    mod_name: &str,
    rel_file: &str,
    doc: &Document<'_>,
    field: &str,
) -> Vec<ViewEntry> {
    let mut results = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        let tag = node.tag_name().name();
        if tag == "record" && node.attribute("model") == Some("ir.ui.view") {
            let Some(id) = node
                .attribute("id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let xmlid = qualify(mod_name, id);
            let mut target_model = None;
            let mut inherit_id = None;
            let mut usages = Vec::new();

            for ch in node
                .children()
                .filter(|c| c.is_element() && c.tag_name().name() == "field")
            {
                match ch.attribute("name") {
                    Some("model") => {
                        target_model = ch
                            .text()
                            .map(|t| t.trim().to_string())
                            .filter(|s| !s.is_empty());
                    }
                    Some("inherit_id") => {
                        inherit_id = ch.attribute("ref").map(|r| qualify(mod_name, r.trim()));
                    }
                    Some("arch") => {
                        collect_arch_field_usages(ch, doc, field, &mut usages);
                    }
                    _ => {}
                }
            }
            if !usages.is_empty() {
                results.push(ViewEntry {
                    module: mod_name.to_string(),
                    xmlid,
                    file: rel_file.to_string(),
                    target_model,
                    inherit_id,
                    kind: "view".to_string(),
                    usages,
                });
            }
        } else if tag == "template" {
            let Some(id) = node
                .attribute("id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let xmlid = qualify(mod_name, id);
            let inherit_id = node
                .attribute("inherit_id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|r| qualify(mod_name, r));
            let mut usages = Vec::new();
            collect_arch_field_usages(node, doc, field, &mut usages);
            if !usages.is_empty() {
                results.push(ViewEntry {
                    module: mod_name.to_string(),
                    xmlid,
                    file: rel_file.to_string(),
                    target_model: None,
                    inherit_id,
                    kind: "template".to_string(),
                    usages,
                });
            }
        }
    }
    results
}

fn collect_arch_field_usages(
    root: roxmltree::Node<'_, '_>,
    doc: &Document<'_>,
    field: &str,
    out: &mut Vec<(usize, String)>,
) {
    for el in root.descendants().filter(|n| n.is_element() && n != &root) {
        let tag = el.tag_name().name();
        let line = doc.text_pos_at(el.range().start).row as usize;
        if tag == "field" && el.attribute("name") == Some(field) {
            out.push((line, format!("<field name=\"{field}\">")));
            continue;
        }
        for attr in el.attributes() {
            let aname = attr.name();
            let aval = attr.value();
            if matches!(
                aname,
                "invisible"
                    | "readonly"
                    | "required"
                    | "domain"
                    | "t-field"
                    | "t-esc"
                    | "t-out"
                    | "expr"
            ) && contains_field_ident(aval, field)
            {
                let snippet = if aval.len() > 80 {
                    format!("{}...", &aval[..80])
                } else {
                    aval.to_string()
                };
                out.push((line, format!("{aname}=\"{snippet}\"")));
            }
        }
    }
}

fn contains_field_ident(expr: &str, field: &str) -> bool {
    let bytes = expr.as_bytes();
    let fbytes = field.as_bytes();
    if fbytes.is_empty() || bytes.len() < fbytes.len() {
        return false;
    }
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut start = 0;
    while let Some(pos) = expr[start..].find(field) {
        let abs = start + pos;
        let before_ok = abs == 0 || !is_ident(bytes[abs - 1]);
        let after_pos = abs + fbytes.len();
        let after_ok = after_pos >= bytes.len() || !is_ident(bytes[after_pos]);
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn qualify(module: &str, raw: &str) -> String {
    if raw.contains('.') {
        raw.to_string()
    } else {
        format!("{module}.{raw}")
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct MethodOverride {
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    pub class_name: String,
    pub kind: String,
    pub params: String,
    pub decorators: Vec<String>,
    pub calls_super: bool,
    pub breaks_super_chain: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MethodReport {
    pub model: String,
    pub method: String,
    pub scope_module: Option<String>,
    pub only_local: bool,
    pub modules_scanned: usize,
    pub total_overrides_count: usize,
    pub overrides_count: usize,
    pub breaks_super_count: usize,
    pub overrides: Vec<MethodOverride>,
}

pub fn inspect_method(
    graph: &ModuleGraph,
    target: &str,
    scope_module: Option<&str>,
    only_local: bool,
) -> Result<MethodReport, String> {
    let (model, method) = split_model_symbol(target, "method")?;
    let model_report = inspect_model(
        graph,
        &ModelQuery {
            model,
            scope_module,
            limit: usize::MAX,
            include_tests: false,
            only_local: false,
        },
    )?;

    let mut overrides = Vec::new();
    for c in &model_report.contributions {
        for m in &c.methods {
            if m.name == method {
                overrides.push(MethodOverride {
                    module: c.module.clone(),
                    is_local: c.is_local,
                    path: c.path.clone(),
                    file: c.file.clone(),
                    line: m.line,
                    class_name: c.class_name.clone(),
                    kind: c.kind.clone(),
                    params: m.params.clone(),
                    decorators: m.decorators.clone(),
                    calls_super: m.calls_super,
                    breaks_super_chain: false,
                });
            }
        }
    }

    // Compute super() chain breaks on the FULL topological chain before optional --only-local filtering
    for (idx, ov) in overrides.iter_mut().enumerate() {
        if idx > 0 && !ov.calls_super {
            ov.breaks_super_chain = true;
        }
    }
    let total_overrides_count = overrides.len();
    if only_local {
        overrides.retain(|ov| ov.is_local);
    }
    let breaks_super_count = overrides.iter().filter(|ov| ov.breaks_super_chain).count();

    Ok(MethodReport {
        model: model.to_string(),
        method: method.to_string(),
        scope_module: scope_module.map(String::from),
        only_local,
        modules_scanned: model_report.modules_scanned,
        total_overrides_count,
        overrides_count: overrides.len(),
        breaks_super_count,
        overrides,
    })
}

pub fn render_method_text(r: &MethodReport) -> String {
    let mut lines = Vec::new();
    let scope = r
        .scope_module
        .as_deref()
        .map(|s| format!(" (scope: {s})"))
        .unwrap_or_default();
    let override_summary = if r.only_local {
        format!(
            "{} local / {} total override(s)",
            r.overrides_count, r.total_overrides_count
        )
    } else {
        format!("{} override(s)", r.overrides_count)
    };
    lines.push(format!(
        "Method: {}.{}{} | scanned {} modules | {override_summary} | {} chain break(s)",
        r.model, r.method, scope, r.modules_scanned, r.breaks_super_count
    ));
    for (idx, ov) in r.overrides.iter().enumerate() {
        let super_tag = if ov.breaks_super_chain {
            "BREAKS super() CHAIN"
        } else if ov.calls_super {
            "calls super()"
        } else {
            "base"
        };
        let decs = if ov.decorators.is_empty() {
            String::new()
        } else {
            format!(" [{}]", ov.decorators.join(" "))
        };
        let local_tag = if ov.is_local { " [local]" } else { "" };
        lines.push(format!(
            "  {}. [{}]{local_tag} def {}{} ({}:{}) — {super_tag}{decs}",
            idx + 1,
            ov.module,
            r.method,
            ov.params,
            ov.path,
            ov.line
        ));
    }
    lines.join("\n")
}

pub fn render_field_text(r: &FieldReport) -> String {
    let mut lines = Vec::new();
    let scope = r
        .scope_module
        .as_deref()
        .map(|s| format!(" (scope: {s})"))
        .unwrap_or_default();
    let local_note = if r.only_local { " [only-local]" } else { "" };
    lines.push(format!(
        "Field: {}.{}{} | scanned {} modules",
        r.model,
        r.field,
        if scope.is_empty() {
            local_note.to_string()
        } else {
            format!("{scope}{local_note}")
        },
        r.modules_scanned
    ));

    lines.push(format!(
        "Definitions / overrides ({}):",
        r.definitions.len()
    ));
    for d in &r.definitions {
        let mut attrs = Vec::new();
        if let Some(ref cm) = d.info.comodel_name {
            attrs.push(format!("->{cm}"));
        }
        if let Some(ref comp) = d.info.compute {
            attrs.push(format!("compute={comp}"));
        }
        if let Some(ref inv) = d.info.inverse {
            attrs.push(format!("inverse={inv}"));
        }
        if let Some(ref sr) = d.info.search {
            attrs.push(format!("search={sr}"));
        }
        if let Some(ref rel) = d.info.related {
            attrs.push(format!("related={rel}"));
        }
        if let Some(s) = d.info.store {
            attrs.push(format!("store={s}"));
        }
        if let Some(req) = d.info.required {
            attrs.push(format!("required={req}"));
        }
        if let Some(ro) = d.info.readonly {
            attrs.push(format!("readonly={ro}"));
        }
        if let Some(ref g) = d.info.groups {
            attrs.push(format!("groups={g}"));
        }
        if d.info.selection_add {
            attrs.push("selection_add".to_string());
        }
        if let Some(tr) = d.info.tracking {
            attrs.push(format!("tracking={tr}"));
        }
        let local_tag = if d.is_local { " [local]" } else { "" };
        lines.push(format!(
            "  - [{}]{local_tag} {} {} ({}:{}) {}",
            d.module,
            d.kind,
            d.info.field_type,
            d.path,
            d.line,
            attrs.join(" ")
        ));
    }

    if !r.reactive_methods.is_empty() {
        lines.push(format!("Reactive methods ({}):", r.reactive_methods.len()));
        for m in &r.reactive_methods {
            let local_tag = if m.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - [{}]{local_tag} def {} ({}:{}) [{}]",
                m.module,
                m.name,
                m.path,
                m.line,
                m.reasons.join(", ")
            ));
        }
    }

    if !r.cross_model_reactive_methods.is_empty() {
        lines.push(format!(
            "Cross-model reactive methods ({}):",
            r.cross_model_reactive_methods.len()
        ));
        for m in &r.cross_model_reactive_methods {
            let local_tag = if m.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - [{}]{local_tag} {}.def {} ({}:{}) [{}]",
                m.module,
                m.model,
                m.name,
                m.path,
                m.line,
                m.reasons.join(", ")
            ));
        }
    }

    if !r.view_usages.is_empty() {
        lines.push(format!(
            "View / template usages ({}{}):",
            r.view_usages_count,
            if r.view_usages_truncated {
                ", truncated"
            } else {
                ""
            }
        ));
        for u in &r.view_usages {
            let local_tag = if u.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - [{}]{local_tag} {} {} ({}:{})",
                u.module, u.xmlid, u.usage, u.path, u.line
            ));
        }
    }

    lines.join("\n")
}
