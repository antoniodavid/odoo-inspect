use crate::graph::ModuleGraph;
use crate::model_cmd::{inspect_model, AclRow, ModelQuery};
use rayon::prelude::*;
use roxmltree::{Document, Node};
use serde::Serialize;
use std::fs;

#[derive(Debug, Clone, Serialize)]
pub struct RecordRuleInfo {
    pub module: String,
    pub is_local: bool,
    pub xmlid: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub path: String,
    pub file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain_force: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
    pub global: bool,
    pub permissions: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FieldGroupInfo {
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    pub field: String,
    pub groups: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SecurityReport {
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_module: Option<String>,
    pub only_local: bool,
    pub modules_scanned: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub acl_rows: Vec<AclRow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub record_rules: Vec<RecordRuleInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub field_groups: Vec<FieldGroupInfo>,
}

pub fn inspect_security(
    graph: &ModuleGraph,
    model: &str,
    scope_module: Option<&str>,
    only_local: bool,
) -> Result<SecurityReport, String> {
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

    let mut field_groups = Vec::new();
    for c in &model_report.contributions {
        for f in &c.fields {
            if let Some(ref g) = f.groups {
                field_groups.push(FieldGroupInfo {
                    module: c.module.clone(),
                    is_local: c.is_local,
                    path: c.path.clone(),
                    file: c.file.clone(),
                    line: f.line,
                    field: f.name.clone(),
                    groups: g.clone(),
                });
            }
        }
    }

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

    let model_xml_suffix = format!("model_{}", model.replace('.', "_"));
    let mut record_rules: Vec<RecordRuleInfo> = module_names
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
                let Ok(text) = fs::read_to_string(&full) else {
                    continue;
                };
                if !text.contains("ir.rule") || !text.contains(&model_xml_suffix) {
                    continue;
                }
                let Ok(doc) = Document::parse(&text) else {
                    continue;
                };
                for rec in doc
                    .descendants()
                    .filter(|n| n.is_element() && n.tag_name().name() == "record")
                {
                    if rec.attribute("model") != Some("ir.rule") {
                        continue;
                    }
                    if let Some(rule) = parse_ir_rule(mod_name, rel, rec, &doc, &model_xml_suffix) {
                        local.push(rule);
                    }
                }
            }
            local
        })
        .collect();

    for r in &mut record_rules {
        r.is_local = graph.is_local_module(&r.module);
        r.path = graph.resolve_file_path(&r.module, &r.file);
    }

    let mut acl_rows = model_report.acl_rows;
    if only_local {
        acl_rows.retain(|a| a.is_local);
        record_rules.retain(|r| r.is_local);
        field_groups.retain(|fg| fg.is_local);
    }

    record_rules.sort_by_key(|r| {
        (
            graph
                .order_index
                .get(&r.module)
                .copied()
                .unwrap_or(usize::MAX),
            r.file.clone(),
            r.line,
        )
    });

    Ok(SecurityReport {
        model: model.to_string(),
        scope_module: scope_module.map(String::from),
        only_local,
        modules_scanned: model_report.modules_scanned,
        acl_rows,
        record_rules,
        field_groups,
    })
}

fn parse_ir_rule(
    mod_name: &str,
    rel_file: &str,
    rec: Node<'_, '_>,
    doc: &Document<'_>,
    model_xml_suffix: &str,
) -> Option<RecordRuleInfo> {
    let raw_id = rec.attribute("id").map(str::trim).unwrap_or("");
    let xmlid = if raw_id.contains('.') {
        raw_id.to_string()
    } else if raw_id.is_empty() {
        format!("{mod_name}.<anonymous>")
    } else {
        format!("{mod_name}.{raw_id}")
    };

    let mut matches_model = false;
    let mut name = None;
    let mut domain_force = None;
    let mut groups = Vec::new();
    let mut explicit_global: Option<bool> = None;
    let mut perm_read = true;
    let mut perm_write = true;
    let mut perm_create = true;
    let mut perm_unlink = true;

    for ch in rec
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "field")
    {
        match ch.attribute("name").unwrap_or("") {
            "model_id" => {
                if let Some(r) = ch.attribute("ref").map(str::trim) {
                    if r == model_xml_suffix || r.ends_with(&format!(".{model_xml_suffix}")) {
                        matches_model = true;
                    }
                }
            }
            "name" => {
                name = ch
                    .text()
                    .map(|t| t.trim().to_string())
                    .filter(|s| !s.is_empty());
            }
            "domain_force" => {
                domain_force = ch
                    .text()
                    .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
                    .filter(|s| !s.is_empty());
            }
            "groups" => {
                if let Some(r) = ch.attribute("ref").map(str::trim).filter(|s| !s.is_empty()) {
                    groups.push(r.to_string());
                }
                if let Some(ev) = ch.attribute("eval") {
                    groups.extend(extract_eval_refs(ev));
                }
            }
            "global" => {
                explicit_global = parse_bool_field(ch);
            }
            "perm_read" => {
                if let Some(b) = parse_bool_field(ch) {
                    perm_read = b;
                }
            }
            "perm_write" => {
                if let Some(b) = parse_bool_field(ch) {
                    perm_write = b;
                }
            }
            "perm_create" => {
                if let Some(b) = parse_bool_field(ch) {
                    perm_create = b;
                }
            }
            "perm_unlink" => {
                if let Some(b) = parse_bool_field(ch) {
                    perm_unlink = b;
                }
            }
            _ => {}
        }
    }

    if !matches_model {
        return None;
    }

    groups.sort();
    groups.dedup();
    let global = explicit_global.unwrap_or(groups.is_empty());
    let permissions = format!(
        "{}{}{}{}",
        if perm_read { 'r' } else { '-' },
        if perm_write { 'w' } else { '-' },
        if perm_create { 'c' } else { '-' },
        if perm_unlink { 'u' } else { '-' }
    );

    Some(RecordRuleInfo {
        module: mod_name.to_string(),
        is_local: false,
        xmlid,
        name,
        path: String::new(),
        file: rel_file.to_string(),
        line: doc.text_pos_at(rec.range().start).row as usize,
        domain_force,
        groups,
        global,
        permissions,
    })
}

fn parse_bool_field(node: Node<'_, '_>) -> Option<bool> {
    let raw = node
        .attribute("eval")
        .or_else(|| node.text())?
        .trim()
        .to_ascii_lowercase();
    match raw.as_str() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

fn extract_eval_refs(eval: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = eval;
    while let Some(pos) = rest.find("ref(") {
        rest = &rest[pos + 4..];
        let trimmed = rest.trim_start();
        let Some(quote) = trimmed.chars().next().filter(|c| *c == '\'' || *c == '"') else {
            continue;
        };
        let after_q = &trimmed[quote.len_utf8()..];
        if let Some(end) = after_q.find(quote) {
            let val = after_q[..end].trim();
            if !val.is_empty() {
                out.push(val.to_string());
            }
            rest = &after_q[end + quote.len_utf8()..];
        } else {
            break;
        }
    }
    out
}

pub fn render_security_text(r: &SecurityReport) -> String {
    let mut lines = Vec::new();
    let scope = r
        .scope_module
        .as_deref()
        .map(|s| format!(" (scope: {s})"))
        .unwrap_or_default();
    let local_note = if r.only_local { " [only-local]" } else { "" };
    lines.push(format!(
        "Security for {}{scope}{local_note} | scanned {} modules | {} ACLs | {} ir.rule | {} field groups",
        r.model,
        r.modules_scanned,
        r.acl_rows.len(),
        r.record_rules.len(),
        r.field_groups.len()
    ));

    if !r.acl_rows.is_empty() {
        lines.push("\nACL rows:".to_string());
        for a in &r.acl_rows {
            let tag = if a.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - [{}]{tag} {} group={} {} ({}:{})",
                a.module,
                a.id,
                if a.group_id.is_empty() {
                    "<all>"
                } else {
                    &a.group_id
                },
                a.permissions,
                a.path,
                a.line
            ));
            if let Some(ref dom) = a.domain {
                lines.push(format!("      domain: {dom}"));
            }
        }
    }

    if !r.record_rules.is_empty() {
        lines.push("\nRecord rules (ir.rule):".to_string());
        for rule in &r.record_rules {
            let tag = if rule.is_local { " [local]" } else { "" };
            let scope_tag = if rule.global {
                "GLOBAL".to_string()
            } else {
                format!("groups=[{}]", rule.groups.join(", "))
            };
            lines.push(format!(
                "  - [{}]{tag} {} {} {} ({}:{})",
                rule.module, rule.xmlid, rule.permissions, scope_tag, rule.path, rule.line
            ));
            if let Some(ref dom) = rule.domain_force {
                lines.push(format!("      domain: {dom}"));
            }
        }
    }

    if !r.field_groups.is_empty() {
        lines.push("\nField groups:".to_string());
        for fg in &r.field_groups {
            let tag = if fg.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - [{}]{tag} {} groups={} ({}:{})",
                fg.module, fg.field, fg.groups, fg.path, fg.line
            ));
        }
    }

    lines.join("\n")
}
