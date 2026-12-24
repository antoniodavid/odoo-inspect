use crate::compat_cmd::{
    check_compat, render_compat_text, to_view as compat_to_view, CompatReport, CompatReportView,
};
use crate::graph::ModuleGraph;
use crate::model_cmd::collect_model_schemas;
use crate::verify_views_cmd::{
    render_verify_views_text, verify_views_with_schemas, VerifyViewsReport,
};
use crate::xml_index::{render_verify_refs_text, verify_refs_with_models, VerifyRefsReport};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize)]
pub struct VerifyReport {
    pub module: String,
    pub ok: bool,
    pub refs: VerifyRefsReport,
    pub views: VerifyViewsReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compat: Option<CompatReport>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VerifyReportView {
    pub module: String,
    pub ok: bool,
    pub refs: VerifyRefsReport,
    pub views: VerifyViewsReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compat: Option<CompatReportView>,
}

pub fn to_view(r: &VerifyReport) -> VerifyReportView {
    VerifyReportView {
        module: r.module.clone(),
        ok: r.ok,
        refs: r.refs.clone(),
        views: r.views.clone(),
        compat: r.compat.as_ref().map(compat_to_view),
    }
}

pub fn run_verify(
    graph: &ModuleGraph,
    module_name: &str,
    compat_target: Option<&str>,
) -> Result<VerifyReport, String> {
    if !graph.modules.contains_key(module_name) {
        return Err(format!(
            "module '{module_name}' not found in resolved addons_path"
        ));
    }
    let deps_closure: Vec<String> = graph
        .transitive_depends_set(module_name)
        .into_iter()
        .collect();
    let schemas = collect_model_schemas(graph, &deps_closure);
    let mut known_models: BTreeSet<String> = BTreeSet::new();
    for (model_name, schema) in &schemas {
        known_models.insert(model_name.clone());
        for inh in &schema.inherits {
            known_models.insert(inh.clone());
        }
    }
    let refs = verify_refs_with_models(graph, module_name, Some(&known_models))?;
    let views = verify_views_with_schemas(graph, module_name, Some(&schemas))?;
    let compat = match compat_target {
        Some(target) => Some(check_compat(graph, module_name, target)?),
        None => None,
    };
    let ok = refs.ok && views.ok && compat.as_ref().is_none_or(|c| c.ok);
    Ok(VerifyReport {
        module: module_name.to_string(),
        ok,
        refs,
        views,
        compat,
    })
}

pub fn render_verify_text(r: &VerifyReport) -> String {
    let mut lines = Vec::new();
    let compat_status = match &r.compat {
        Some(c) => format!(
            " | compat({})={}",
            c.target_series,
            if c.ok { "OK" } else { "FAILED" }
        ),
        None => String::new(),
    };
    lines.push(format!(
        "verify {}: {} (refs={}, views={}{compat_status})",
        r.module,
        if r.ok { "OK" } else { "FAILED" },
        if r.refs.ok { "OK" } else { "FAILED" },
        if r.views.ok { "OK" } else { "FAILED" },
    ));
    lines.push(String::new());
    lines.push(render_verify_refs_text(&r.refs));
    lines.push(String::new());
    lines.push(render_verify_views_text(&r.views));
    if let Some(ref c) = r.compat {
        lines.push(String::new());
        lines.push(render_compat_text(c));
    }
    lines.join("\n")
}

fn sarif_result(rule_id: &str, level: &str, message: &str, uri: &str, line: usize) -> Value {
    json!({
        "ruleId": rule_id,
        "level": level,
        "message": { "text": message },
        "locations": [{
            "physicalLocation": {
                "artifactLocation": { "uri": uri },
                "region": { "startLine": line.max(1) }
            }
        }]
    })
}

fn push_refs_results(r: &VerifyRefsReport, out: &mut Vec<Value>) {
    for f in &r.missing_refs {
        out.push(sarif_result(&f.kind, "error", &f.detail, &f.path, f.line));
    }
    for f in &r.undeclared_dependencies {
        out.push(sarif_result(&f.kind, "error", &f.detail, &f.path, f.line));
    }
}

fn push_views_results(r: &VerifyViewsReport, out: &mut Vec<Value>) {
    for f in &r.missing_fields {
        out.push(sarif_result(&f.kind, "error", &f.detail, &f.path, f.line));
    }
    for f in &r.missing_xpath_targets {
        out.push(sarif_result(&f.kind, "error", &f.detail, &f.path, f.line));
    }
}

fn push_compat_results(r: &CompatReport, out: &mut Vec<Value>) {
    for f in &r.findings {
        let level = if f.severity == "error" {
            "error"
        } else {
            "warning"
        };
        out.push(sarif_result(&f.rule, level, &f.message, &f.path, f.line));
    }
}

fn build_sarif_document(results: Vec<Value>) -> String {
    let doc = json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "odoo-inspect",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": "https://github.com/antoniodavid/odoo-inspect"
                }
            },
            "results": results
        }]
    });
    serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".to_string())
}

pub fn render_verify_refs_sarif(r: &VerifyRefsReport) -> String {
    let mut results = Vec::new();
    push_refs_results(r, &mut results);
    build_sarif_document(results)
}

pub fn render_verify_views_sarif(r: &VerifyViewsReport) -> String {
    let mut results = Vec::new();
    push_views_results(r, &mut results);
    build_sarif_document(results)
}

pub fn render_compat_sarif(r: &CompatReport) -> String {
    let mut results = Vec::new();
    push_compat_results(r, &mut results);
    build_sarif_document(results)
}

pub fn render_verify_sarif(r: &VerifyReport) -> String {
    let mut results = Vec::new();
    push_refs_results(&r.refs, &mut results);
    push_views_results(&r.views, &mut results);
    if let Some(ref c) = r.compat {
        push_compat_results(c, &mut results);
    }
    build_sarif_document(results)
}
