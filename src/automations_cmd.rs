use crate::graph::ModuleGraph;
use ignore::WalkBuilder;
use rayon::prelude::*;
use roxmltree::{Document, Node};
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use tree_sitter::{Node as TsNode, Parser};

#[derive(Debug, Clone, Serialize)]
pub struct CronInfo {
    pub xmlid: String,
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval_number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval_type: Option<String>,
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_snippet: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MailTemplateInfo {
    pub xmlid: String,
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email_to: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BaseAutomationInfo {
    pub xmlid: String,
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter_domain: Option<String>,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct WizardInfo {
    pub module: String,
    pub is_local: bool,
    pub model: String,
    pub class_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub related_models: Vec<String>,
    pub path: String,
    pub file: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct AutomationsReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_filter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_module: Option<String>,
    pub only_local: bool,
    pub modules_scanned: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub crons: Vec<CronInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mail_templates: Vec<MailTemplateInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub base_automations: Vec<BaseAutomationInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub wizards: Vec<WizardInfo>,
}

#[derive(Debug, Clone)]
pub struct AutomationsQuery<'a> {
    pub model: Option<&'a str>,
    pub scope_module: Option<&'a str>,
    pub only_local: bool,
}

#[derive(Default)]
struct ModuleAutomationsScan {
    crons: Vec<CronInfo>,
    mail_templates: Vec<MailTemplateInfo>,
    base_automations: Vec<BaseAutomationInfo>,
    wizards: Vec<WizardInfo>,
}

fn qualify(module: &str, raw: &str) -> String {
    if raw.contains('.') {
        raw.to_string()
    } else {
        format!("{module}.{raw}")
    }
}

fn field_text(node: Node<'_, '_>) -> Option<String> {
    node.text()
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
}

fn parse_bool(node: Node<'_, '_>) -> Option<bool> {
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

fn truncate_snippet(s: &str, max_chars: usize) -> String {
    let single = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= max_chars {
        single
    } else {
        format!("{}...", single.chars().take(max_chars).collect::<String>())
    }
}

fn matches_model(
    model_ref: Option<&str>,
    model_filter: Option<&str>,
    suffix: Option<&str>,
) -> bool {
    let Some(mf) = model_filter else {
        return true;
    };
    let Some(r) = model_ref.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let sfx = suffix.unwrap_or("");
    r == mf || r == sfx || r.ends_with(&format!(".{sfx}"))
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

fn extract_py_str(node: TsNode<'_>, src: &[u8]) -> Option<String> {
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

fn scan_module_automations(
    graph: &ModuleGraph,
    mod_name: &str,
    model_filter: Option<&str>,
    model_suffix: Option<&str>,
) -> ModuleAutomationsScan {
    let mut scan = ModuleAutomationsScan::default();
    let Some(info) = graph.modules.get(mod_name) else {
        return scan;
    };
    let is_local = info.is_local;

    for rel in info.manifest.data.iter().chain(info.manifest.demo.iter()) {
        if !rel.ends_with(".xml") {
            continue;
        }
        let full = info.path.join(rel);
        let Ok(text) = fs::read_to_string(&full) else {
            continue;
        };
        if !(text.contains("ir.cron")
            || text.contains("mail.template")
            || text.contains("base.automation"))
        {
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
            let raw_id = rec.attribute("id").unwrap_or("").trim();
            if raw_id.is_empty() {
                continue;
            }
            let xmlid = qualify(mod_name, raw_id);
            let rec_model = rec.attribute("model").unwrap_or("").trim();
            let line = doc.text_pos_at(rec.range().start).row as usize;

            match rec_model {
                "ir.cron" => {
                    let mut name = None;
                    let mut model_ref = None;
                    let mut interval_number = None;
                    let mut interval_type = None;
                    let mut active = true;
                    let mut code_snippet = None;

                    for ch in rec
                        .children()
                        .filter(|c| c.is_element() && c.tag_name().name() == "field")
                    {
                        match ch.attribute("name").unwrap_or("") {
                            "name" => name = field_text(ch),
                            "model_id" => {
                                model_ref = ch.attribute("ref").map(|r| qualify(mod_name, r.trim()))
                            }
                            "interval_number" => {
                                interval_number = ch
                                    .attribute("eval")
                                    .or_else(|| ch.text())
                                    .and_then(|s| s.trim().parse::<i32>().ok());
                            }
                            "interval_type" => interval_type = field_text(ch),
                            "active" => {
                                if let Some(b) = parse_bool(ch) {
                                    active = b;
                                }
                            }
                            "code" => {
                                code_snippet = ch
                                    .text()
                                    .map(|t| truncate_snippet(t, 120))
                                    .filter(|s| !s.is_empty());
                            }
                            _ => {}
                        }
                    }

                    if matches_model(model_ref.as_deref(), model_filter, model_suffix) {
                        scan.crons.push(CronInfo {
                            xmlid,
                            module: mod_name.to_string(),
                            is_local,
                            path: canon.clone(),
                            file: rel.clone(),
                            line,
                            name,
                            model_ref,
                            interval_number,
                            interval_type,
                            active,
                            code_snippet,
                        });
                    }
                }
                "mail.template" => {
                    let mut name = None;
                    let mut model_ref = None;
                    let mut subject = None;
                    let mut email_to = None;

                    for ch in rec
                        .children()
                        .filter(|c| c.is_element() && c.tag_name().name() == "field")
                    {
                        match ch.attribute("name").unwrap_or("") {
                            "name" => name = field_text(ch),
                            "model_id" => {
                                model_ref = ch.attribute("ref").map(|r| qualify(mod_name, r.trim()))
                            }
                            "subject" => subject = field_text(ch),
                            "email_to" => email_to = field_text(ch),
                            _ => {}
                        }
                    }

                    if matches_model(model_ref.as_deref(), model_filter, model_suffix) {
                        scan.mail_templates.push(MailTemplateInfo {
                            xmlid,
                            module: mod_name.to_string(),
                            is_local,
                            path: canon.clone(),
                            file: rel.clone(),
                            line,
                            name,
                            model_ref,
                            subject,
                            email_to,
                        });
                    }
                }
                "base.automation" => {
                    let mut name = None;
                    let mut model_ref = None;
                    let mut trigger = None;
                    let mut state = None;
                    let mut filter_domain = None;
                    let mut active = true;

                    for ch in rec
                        .children()
                        .filter(|c| c.is_element() && c.tag_name().name() == "field")
                    {
                        match ch.attribute("name").unwrap_or("") {
                            "name" => name = field_text(ch),
                            "model_id" => {
                                model_ref = ch.attribute("ref").map(|r| qualify(mod_name, r.trim()))
                            }
                            "trigger" => trigger = field_text(ch),
                            "state" => state = field_text(ch),
                            "filter_domain" => filter_domain = field_text(ch),
                            "active" => {
                                if let Some(b) = parse_bool(ch) {
                                    active = b;
                                }
                            }
                            _ => {}
                        }
                    }

                    if matches_model(model_ref.as_deref(), model_filter, model_suffix) {
                        scan.base_automations.push(BaseAutomationInfo {
                            xmlid,
                            module: mod_name.to_string(),
                            is_local,
                            path: canon.clone(),
                            file: rel.clone(),
                            line,
                            name,
                            model_ref,
                            trigger,
                            state,
                            filter_domain,
                            active,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    for py_file in walk_py_files(&info.path) {
        let Ok(src) = fs::read_to_string(&py_file) else {
            continue;
        };
        if !src.contains("TransientModel") {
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
        let bytes = src.as_bytes();

        let mut rc = tree.root_node().walk();
        for top in tree.root_node().named_children(&mut rc) {
            let cls = if top.kind() == "class_definition" {
                Some(top)
            } else {
                None
            };
            let Some(cls) = cls else { continue };
            let Some(supers) = cls.child_by_field_name("superclasses") else {
                continue;
            };
            let Ok(sup_text) = supers.utf8_text(bytes) else {
                continue;
            };
            if !sup_text.contains("TransientModel") {
                continue;
            }
            let class_name = cls
                .child_by_field_name("name")
                .and_then(|n| n.utf8_text(bytes).ok())
                .unwrap_or("Wizard")
                .to_string();
            let Some(body) = cls.child_by_field_name("body") else {
                continue;
            };
            let mut model = None;
            let mut description = None;
            let mut related = BTreeSet::new();

            let mut bc = body.walk();
            for stmt in body.named_children(&mut bc) {
                let Some(assign) = (stmt.kind() == "expression_statement")
                    .then(|| stmt.named_child(0))
                    .flatten()
                    .filter(|n| n.kind() == "assignment")
                else {
                    continue;
                };
                let (Some(lhs), Some(rhs)) = (
                    assign.child_by_field_name("left"),
                    assign.child_by_field_name("right"),
                ) else {
                    continue;
                };
                let Ok(attr) = lhs.utf8_text(bytes) else {
                    continue;
                };
                match attr {
                    "_name" => model = extract_py_str(rhs, bytes),
                    "_description" => description = extract_py_str(rhs, bytes),
                    _ if rhs.kind() == "call" => {
                        let fn_text = rhs
                            .child_by_field_name("function")
                            .and_then(|n| n.utf8_text(bytes).ok())
                            .unwrap_or("");
                        if matches!(
                            fn_text,
                            "fields.Many2one" | "fields.One2many" | "fields.Many2many"
                        ) {
                            if let Some(args) = rhs.child_by_field_name("arguments") {
                                let mut ac = args.walk();
                                let mut pos = 0usize;
                                for arg in args.named_children(&mut ac) {
                                    if arg.kind() == "keyword_argument" {
                                        if arg
                                            .child_by_field_name("name")
                                            .and_then(|n| n.utf8_text(bytes).ok())
                                            == Some("comodel_name")
                                        {
                                            if let Some(v) = arg
                                                .child_by_field_name("value")
                                                .and_then(|vn| extract_py_str(vn, bytes))
                                            {
                                                related.insert(v);
                                            }
                                        }
                                    } else if arg.kind() != "comment" {
                                        if pos == 0 {
                                            if let Some(v) = extract_py_str(arg, bytes) {
                                                related.insert(v);
                                            }
                                        }
                                        pos += 1;
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }

            let Some(model_name) = model else { continue };
            let related_models: Vec<String> = related.into_iter().collect();
            if let Some(mf) = model_filter {
                if model_name != mf && !related_models.iter().any(|rm| rm == mf) {
                    continue;
                }
            }
            scan.wizards.push(WizardInfo {
                module: mod_name.to_string(),
                is_local,
                model: model_name,
                class_name,
                description,
                related_models,
                path: canon.clone(),
                file: rel.clone(),
                line: cls.start_position().row + 1,
            });
        }
    }

    scan
}

pub fn inspect_automations(
    graph: &ModuleGraph,
    query: &AutomationsQuery<'_>,
) -> Result<AutomationsReport, String> {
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

    let model_suffix = query
        .model
        .map(|m| format!("model_{}", m.replace('.', "_")));
    let scans: Vec<ModuleAutomationsScan> = module_names
        .par_iter()
        .map(|name| scan_module_automations(graph, name, query.model, model_suffix.as_deref()))
        .collect();

    let mut crons = Vec::new();
    let mut mail_templates = Vec::new();
    let mut base_automations = Vec::new();
    let mut wizards = Vec::new();

    for s in scans {
        crons.extend(s.crons);
        mail_templates.extend(s.mail_templates);
        base_automations.extend(s.base_automations);
        wizards.extend(s.wizards);
    }

    if query.only_local {
        crons.retain(|x| x.is_local);
        mail_templates.retain(|x| x.is_local);
        base_automations.retain(|x| x.is_local);
        wizards.retain(|x| x.is_local);
    }

    let order = |m: &str| graph.order_index.get(m).copied().unwrap_or(usize::MAX);
    crons.sort_by_key(|x| (order(&x.module), x.file.clone(), x.line));
    mail_templates.sort_by_key(|x| (order(&x.module), x.file.clone(), x.line));
    base_automations.sort_by_key(|x| (order(&x.module), x.file.clone(), x.line));
    wizards.sort_by_key(|x| (order(&x.module), x.file.clone(), x.line));

    Ok(AutomationsReport {
        model_filter: query.model.map(String::from),
        scope_module: query.scope_module.map(String::from),
        only_local: query.only_local,
        modules_scanned: module_names.len(),
        crons,
        mail_templates,
        base_automations,
        wizards,
    })
}

pub fn render_automations_text(r: &AutomationsReport) -> String {
    let mut lines = Vec::new();
    let local_note = if r.only_local {
        " [only-local; pass --all for full workspace]"
    } else {
        ""
    };
    let model_note = r
        .model_filter
        .as_deref()
        .map(|m| format!(" for {m}"))
        .unwrap_or_default();
    lines.push(format!(
        "Automations{model_note}{local_note} | scanned {} modules | {} cron | {} mail.template | {} base.automation | {} wizard",
        r.modules_scanned,
        r.crons.len(),
        r.mail_templates.len(),
        r.base_automations.len(),
        r.wizards.len()
    ));

    if !r.crons.is_empty() {
        lines.push("\nCrons (ir.cron):".to_string());
        for c in &r.crons {
            let tag = if c.is_local { " [local]" } else { "" };
            let active = if c.active { "active" } else { "inactive" };
            let every = format!(
                "{} {}",
                c.interval_number.unwrap_or(1),
                c.interval_type.as_deref().unwrap_or("?")
            );
            lines.push(format!(
                "  - [{}]{tag} {} [{active}] every={every} model={} ({}:{})",
                c.module,
                c.xmlid,
                c.model_ref.as_deref().unwrap_or("?"),
                c.path,
                c.line
            ));
        }
    }

    if !r.mail_templates.is_empty() {
        lines.push("\nMail templates (mail.template):".to_string());
        for mt in &r.mail_templates {
            let tag = if mt.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - [{}]{tag} {} model={} subject={:?} ({}:{})",
                mt.module,
                mt.xmlid,
                mt.model_ref.as_deref().unwrap_or("?"),
                mt.subject.as_deref().unwrap_or(""),
                mt.path,
                mt.line
            ));
        }
    }

    if !r.base_automations.is_empty() {
        lines.push("\nBase automations (base.automation):".to_string());
        for ba in &r.base_automations {
            let tag = if ba.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - [{}]{tag} {} trigger={} model={} ({}:{})",
                ba.module,
                ba.xmlid,
                ba.trigger.as_deref().unwrap_or("?"),
                ba.model_ref.as_deref().unwrap_or("?"),
                ba.path,
                ba.line
            ));
        }
    }

    if !r.wizards.is_empty() {
        lines.push("\nWizards (TransientModel):".to_string());
        for w in &r.wizards {
            let tag = if w.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - [{}]{tag} {} ({}) -> [{}] ({}:{})",
                w.module,
                w.model,
                w.class_name,
                w.related_models.join(", "),
                w.path,
                w.line
            ));
        }
    }

    lines.join("\n")
}
