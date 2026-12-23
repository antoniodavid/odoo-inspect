use crate::graph::ModuleGraph;
use ignore::WalkBuilder;
use roxmltree::Document;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use tree_sitter::{Node, Parser};

#[derive(Debug, Clone, Serialize)]
pub struct CompatFinding {
    pub rule: String,
    pub severity: String, // "error" | "warning"
    pub min_series: String,
    pub path: String,
    pub file: String,
    pub line: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GroupedCompatFinding {
    pub rule: String,
    pub severity: String,
    pub min_series: String,
    pub path: String,
    pub file: String,
    pub lines: Vec<usize>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MigrationScriptInfo {
    pub version: String,
    pub stage: String,
    pub path: String,
    pub file: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CompatReport {
    pub module: String,
    pub target_series: String,
    pub ok: bool,
    pub errors_count: usize,
    pub warnings_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<CompatFinding>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub migrations: Vec<MigrationScriptInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CompatReportView {
    pub module: String,
    pub target_series: String,
    pub ok: bool,
    pub errors_count: usize,
    pub warnings_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<GroupedCompatFinding>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub migrations: Vec<MigrationScriptInfo>,
}

type CompatGroupKey = (bool, String, String, String, String, String);

pub fn group_compat_findings(findings: &[CompatFinding]) -> Vec<GroupedCompatFinding> {
    let mut grouped: std::collections::BTreeMap<CompatGroupKey, Vec<usize>> =
        std::collections::BTreeMap::new();
    for f in findings {
        let key = (
            f.severity != "error",
            f.rule.clone(),
            f.min_series.clone(),
            f.path.clone(),
            f.file.clone(),
            f.message.clone(),
        );
        grouped.entry(key).or_default().push(f.line);
    }
    grouped
        .into_iter()
        .map(
            |((not_error, rule, min_series, path, file, message), mut lines)| {
                lines.sort_unstable();
                lines.dedup();
                GroupedCompatFinding {
                    rule,
                    severity: if not_error {
                        "warning".to_string()
                    } else {
                        "error".to_string()
                    },
                    min_series,
                    path,
                    file,
                    lines,
                    message,
                }
            },
        )
        .collect()
}

pub fn to_view(r: &CompatReport) -> CompatReportView {
    CompatReportView {
        module: r.module.clone(),
        target_series: r.target_series.clone(),
        ok: r.ok,
        errors_count: r.errors_count,
        warnings_count: r.warnings_count,
        findings: group_compat_findings(&r.findings),
        migrations: r.migrations.clone(),
    }
}

fn parse_series(raw: &str) -> Result<(u32, u32), String> {
    let cleaned = raw.trim();
    if cleaned.is_empty() {
        return Err("target series cannot be empty".to_string());
    }
    let mut parts = cleaned.split('.');
    let major = parts
        .next()
        .and_then(|p| p.parse::<u32>().ok())
        .ok_or_else(|| format!("invalid target series '{raw}' (expected e.g. '18.0' or '20.0')"))?;
    let minor = match parts.next() {
        Some(p) => p
            .parse::<u32>()
            .map_err(|_| format!("invalid target series '{raw}'"))?,
        None => 0,
    };
    if parts.next().is_some() {
        return Err(format!("invalid target series '{raw}'"));
    }
    Ok((major, minor))
}

fn walk_files_with_ext(dir: &Path, exts: &[&str], skip_tests: bool) -> Vec<PathBuf> {
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let walker = WalkBuilder::new(dir)
        .hidden(true)
        .git_ignore(true)
        .filter_entry(move |entry| {
            if entry.depth() == 0 {
                return true;
            }
            let name = entry.file_name().to_str().unwrap_or("");
            if matches!(name, "__pycache__" | "lib" | "node_modules" | "migrations") {
                return false;
            }
            if skip_tests && name == "tests" {
                return false;
            }
            true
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
        if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            if exts.contains(&ext) {
                out.push(p.to_path_buf());
            }
        }
    }
    out.sort();
    out
}

fn scan_py_ast(
    node: Node<'_>,
    bytes: &[u8],
    major: u32,
    canon: &str,
    rel: &str,
    findings: &mut Vec<CompatFinding>,
) {
    if major >= 19 && node.kind() == "assignment" {
        if let Some(lhs) = node.child_by_field_name("left") {
            if lhs.utf8_text(bytes).ok() == Some("_sql_constraints") {
                findings.push(CompatFinding {
                    rule: "py_sql_constraints_deprecated".to_string(),
                    severity: "warning".to_string(),
                    min_series: "19.0".to_string(),
                    path: canon.to_string(),
                    file: rel.to_string(),
                    line: node.start_position().row + 1,
                    message:
                        "_sql_constraints is deprecated; prefer models.Constraint / models.Index"
                            .to_string(),
                });
            }
        }
    }
    if major >= 20 && node.kind() == "attribute" {
        if let Some(attr) = node.child_by_field_name("attribute") {
            if attr.utf8_text(bytes).ok() == Some("groups_id") {
                findings.push(CompatFinding {
                    rule: "py_users_groups_id".to_string(),
                    severity: "warning".to_string(),
                    min_series: "20.0".to_string(),
                    path: canon.to_string(),
                    file: rel.to_string(),
                    line: attr.start_position().row + 1,
                    message:
                        "res.users.groups_id was renamed to group_ids / all_group_ids in Odoo 20"
                            .to_string(),
                });
            }
        }
    }
    let mut c = node.walk();
    for ch in node.named_children(&mut c) {
        scan_py_ast(ch, bytes, major, canon, rel, findings);
    }
}

fn collect_migrations(
    graph: &ModuleGraph,
    mod_name: &str,
    mod_path: &Path,
) -> Vec<MigrationScriptInfo> {
    let mig_dir = mod_path.join("migrations");
    if !mig_dir.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Ok(versions) = fs::read_dir(&mig_dir) {
        for v_entry in versions.flatten() {
            let vp = v_entry.path();
            if !vp.is_dir() {
                continue;
            }
            let version = v_entry.file_name().to_string_lossy().to_string();
            if let Ok(files) = fs::read_dir(&vp) {
                for f_entry in files.flatten() {
                    let fp = f_entry.path();
                    if !fp.is_file() || fp.extension().and_then(|e| e.to_str()) != Some("py") {
                        continue;
                    }
                    let fname = f_entry.file_name().to_string_lossy().to_string();
                    let stage = if fname.starts_with("pre-") {
                        "pre"
                    } else if fname.starts_with("post-") {
                        "post"
                    } else if fname.starts_with("end-") {
                        "end"
                    } else {
                        "other"
                    }
                    .to_string();
                    let rel = format!("migrations/{version}/{fname}");
                    let canon = graph.resolve_file_path(mod_name, &rel);
                    out.push(MigrationScriptInfo {
                        version: version.clone(),
                        stage,
                        path: canon,
                        file: rel,
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| a.version.cmp(&b.version).then_with(|| a.file.cmp(&b.file)));
    out
}

pub fn check_compat(
    graph: &ModuleGraph,
    module_name: &str,
    target_series: &str,
) -> Result<CompatReport, String> {
    let (major, minor) = parse_series(target_series)?;
    let normalized_series = format!("{major}.{minor}");
    let info = graph
        .modules
        .get(module_name)
        .ok_or_else(|| format!("module '{module_name}' not found in resolved addons_path"))?;

    let mut findings = Vec::new();

    // 1. Manifest version series check
    if let Some(ref ver) = info.manifest.version {
        let prefix = format!("{major}.{minor}.");
        if !ver.starts_with(&prefix) {
            findings.push(CompatFinding {
                rule: "manifest_version_series".to_string(),
                severity: "warning".to_string(),
                min_series: normalized_series.clone(),
                path: graph.resolve_file_path(module_name, "__manifest__.py"),
                file: "__manifest__.py".to_string(),
                line: 1,
                message: format!("manifest version '{ver}' does not start with '{prefix}'"),
            });
        }
    }

    // 2. Security CSV check (Odoo 20 unified ir.access.csv)
    if major >= 20 {
        let legacy_csv = info.path.join("security/ir.model.access.csv");
        let unified_csv = info.path.join("security/ir.access.csv");
        if legacy_csv.is_file() && !unified_csv.is_file() {
            findings.push(CompatFinding {
                rule: "security_legacy_access_csv".to_string(),
                severity: "warning".to_string(),
                min_series: "20.0".to_string(),
                path: graph.resolve_file_path(module_name, "security/ir.model.access.csv"),
                file: "security/ir.model.access.csv".to_string(),
                line: 1,
                message: "Odoo 20 uses unified security/ir.access.csv (model_id, group_id/id, operation, domain)".to_string(),
            });
        }
    }

    // 3. Data/Demo XML rules
    for rel in info.manifest.data.iter().chain(info.manifest.demo.iter()) {
        if !rel.ends_with(".xml") {
            continue;
        }
        let full = info.path.join(rel);
        let Ok(text) = fs::read_to_string(&full) else {
            continue;
        };
        let Ok(doc) = Document::parse(&text) else {
            continue;
        };
        let canon = graph.resolve_file_path(module_name, rel);

        for rec in doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "record")
        {
            match rec.attribute("model").unwrap_or("") {
                "ir.ui.view" => {
                    for ch in rec.children().filter(|c| {
                        c.is_element()
                            && c.tag_name().name() == "field"
                            && c.attribute("name") == Some("arch")
                    }) {
                        for el in ch.descendants().filter(|n| n.is_element() && n != &ch) {
                            let line = doc.text_pos_at(el.range().start).row as usize;
                            if major >= 17
                                && (el.attribute("attrs").is_some()
                                    || el.attribute("states").is_some())
                            {
                                findings.push(CompatFinding {
                                    rule: "xml_attrs_states_removed".to_string(),
                                    severity: "error".to_string(),
                                    min_series: "17.0".to_string(),
                                    path: canon.clone(),
                                    file: rel.clone(),
                                    line,
                                    message: "attrs= and states= were removed in Odoo 17; use inline Python expressions".to_string(),
                                });
                            }
                            if major >= 18 && el.tag_name().name() == "tree" {
                                findings.push(CompatFinding {
                                    rule: "xml_tree_to_list".to_string(),
                                    severity: "error".to_string(),
                                    min_series: "18.0".to_string(),
                                    path: canon.clone(),
                                    file: rel.clone(),
                                    line,
                                    message: "<tree> view tag was renamed to <list> in Odoo 18"
                                        .to_string(),
                                });
                            }
                        }
                    }
                }
                "ir.actions.act_window" if major >= 18 => {
                    for ch in rec.children().filter(|c| {
                        c.is_element()
                            && c.tag_name().name() == "field"
                            && c.attribute("name") == Some("view_mode")
                    }) {
                        if let Some(txt) = ch.text() {
                            if txt.split(',').any(|t| t.trim() == "tree") {
                                let line = doc.text_pos_at(ch.range().start).row as usize;
                                findings.push(CompatFinding {
                                    rule: "xml_tree_to_list".to_string(),
                                    severity: "error".to_string(),
                                    min_series: "18.0".to_string(),
                                    path: canon.clone(),
                                    file: rel.clone(),
                                    line,
                                    message: "view_mode 'tree' was renamed to 'list' in Odoo 18"
                                        .to_string(),
                                });
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // 4. Python AST rules
    for py_file in walk_files_with_ext(&info.path, &["py"], true) {
        let fname = py_file.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if fname == "__manifest__.py" || fname == "__init__.py" {
            continue;
        }
        let Ok(src) = fs::read_to_string(&py_file) else {
            continue;
        };
        if !src.contains("_sql_constraints") && !src.contains("groups_id") {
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
        let canon = graph.resolve_file_path(module_name, &rel);
        scan_py_ast(
            tree.root_node(),
            src.as_bytes(),
            major,
            &canon,
            &rel,
            &mut findings,
        );
    }

    // 5. Client XML & OWL JS rules
    let static_src = info.path.join("static/src");
    for xml_file in walk_files_with_ext(&static_src, &["xml"], true) {
        if major < 18 {
            continue;
        }
        let Ok(text) = fs::read_to_string(&xml_file) else {
            continue;
        };
        if !text.contains("owl=\"1\"") && !text.contains("owl='1'") {
            continue;
        }
        let Ok(doc) = Document::parse(&text) else {
            continue;
        };
        let rel = xml_file
            .strip_prefix(&info.path)
            .unwrap_or(&xml_file)
            .to_string_lossy()
            .replace('\\', "/");
        let canon = graph.resolve_file_path(module_name, &rel);
        for node in doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "templates")
        {
            if node.attribute("owl") == Some("1") {
                findings.push(CompatFinding {
                    rule: "qweb_owl1_attr".to_string(),
                    severity: "warning".to_string(),
                    min_series: "18.0".to_string(),
                    path: canon.clone(),
                    file: rel.clone(),
                    line: doc.text_pos_at(node.range().start).row as usize,
                    message: "owl=\"1\" attribute on <templates> is obsolete".to_string(),
                });
            }
        }
    }

    if major >= 20 {
        for js_file in walk_files_with_ext(&static_src, &["js", "ts", "mjs"], true) {
            let Ok(text) = fs::read_to_string(&js_file) else {
                continue;
            };
            let rel = js_file
                .strip_prefix(&info.path)
                .unwrap_or(&js_file)
                .to_string_lossy()
                .replace('\\', "/");
            let canon = graph.resolve_file_path(module_name, &rel);
            let has_use_props = text.contains("useProps");
            let has_component = text.contains("extends Component");

            for (idx, line) in text.lines().enumerate() {
                let trimmed = line.trim();
                if trimmed.starts_with("//") || trimmed.starts_with('*') {
                    continue;
                }
                if trimmed.contains("useState(") || trimmed.contains("@web/owl2") {
                    findings.push(CompatFinding {
                        rule: "owl3_usestate_removed".to_string(),
                        severity: "error".to_string(),
                        min_series: "20.0".to_string(),
                        path: canon.clone(),
                        file: rel.clone(),
                        line: idx + 1,
                        message:
                            "useState / @web/owl2 do not exist in OWL 3.0; use signal() / proxy()"
                                .to_string(),
                    });
                }
                if trimmed.contains("useService(\"bus_service\")")
                    || trimmed.contains("useService('bus_service')")
                {
                    findings.push(CompatFinding {
                        rule: "owl3_bus_service_to_plugin".to_string(),
                        severity: "error".to_string(),
                        min_series: "20.0".to_string(),
                        path: canon.clone(),
                        file: rel.clone(),
                        line: idx + 1,
                        message: "useService(\"bus_service\") was replaced by usePlugin(BusPlugin) in Odoo 20".to_string(),
                    });
                }
                if has_component
                    && !has_use_props
                    && trimmed.contains("static props")
                    && trimmed.contains('=')
                {
                    findings.push(CompatFinding {
                        rule: "owl3_props_useprops".to_string(),
                        severity: "warning".to_string(),
                        min_series: "20.0".to_string(),
                        path: canon.clone(),
                        file: rel.clone(),
                        line: idx + 1,
                        message: "OWL 3 components declare props with useProps() + t.* validators instead of static props =".to_string(),
                    });
                }
            }
        }
    }

    let migrations = collect_migrations(graph, module_name, &info.path);
    findings.sort_by_key(|f| {
        (
            f.severity != "error",
            f.file.clone(),
            f.line,
            f.rule.clone(),
        )
    });
    let errors_count = findings.iter().filter(|f| f.severity == "error").count();
    let warnings_count = findings.iter().filter(|f| f.severity == "warning").count();

    Ok(CompatReport {
        module: module_name.to_string(),
        target_series: normalized_series,
        ok: errors_count == 0,
        errors_count,
        warnings_count,
        findings,
        migrations,
    })
}

pub fn render_compat_text(r: &CompatReport) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "check-compat {} -> {}: {} (errors={}, warnings={}, migrations={})",
        r.module,
        r.target_series,
        if r.ok { "OK" } else { "FAILED" },
        r.errors_count,
        r.warnings_count,
        r.migrations.len()
    ));

    if !r.findings.is_empty() {
        lines.push("\nFindings:".to_string());
        for f in group_compat_findings(&r.findings) {
            let line_list = f
                .lines
                .iter()
                .map(|l| l.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let count_tag = if f.lines.len() > 1 {
                format!(" [{}x]", f.lines.len())
            } else {
                String::new()
            };
            lines.push(format!(
                "  - [{}] {} (Odoo {}+) ({}:{line_list}){count_tag} — {}",
                f.severity.to_ascii_uppercase(),
                f.rule,
                f.min_series,
                f.path,
                f.message
            ));
        }
    }

    if !r.migrations.is_empty() {
        lines.push("\nMigration scripts:".to_string());
        for m in &r.migrations {
            lines.push(format!("  - [{}] {} ({})", m.stage, m.version, m.path));
        }
    }

    lines.join("\n")
}
