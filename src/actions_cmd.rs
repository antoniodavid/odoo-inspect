use crate::graph::ModuleGraph;
use rayon::prelude::*;
use roxmltree::{Document, Node};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

#[derive(Debug, Clone, Serialize)]
pub struct ActWindowInfo {
    pub xmlid: String,
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub res_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groups: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReportActionInfo {
    pub xmlid: String,
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print_report_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerActionInfo {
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
    pub binding_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_snippet: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClientActionInfo {
    pub xmlid: String,
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MenuEntryInfo {
    pub xmlid: String,
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groups: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub breadcrumb: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActionsReport {
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_module: Option<String>,
    pub only_local: bool,
    pub modules_scanned: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub act_windows: Vec<ActWindowInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reports: Vec<ReportActionInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub server_actions: Vec<ServerActionInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub client_actions: Vec<ClientActionInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub menus: Vec<MenuEntryInfo>,
}

#[derive(Default)]
struct ModuleActionsScan {
    act_windows: Vec<ActWindowInfo>,
    reports: Vec<ReportActionInfo>,
    server_actions: Vec<ServerActionInfo>,
    client_actions: Vec<ClientActionInfo>,
    menus: Vec<MenuEntryInfo>,
}

fn qualify(module: &str, raw: &str) -> String {
    if raw.contains('.') {
        raw.to_string()
    } else {
        format!("{module}.{raw}")
    }
}

fn matches_model_ref(raw: Option<&str>, model: &str, suffix: &str) -> bool {
    let Some(r) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    r == model || r == suffix || r.ends_with(&format!(".{suffix}"))
}

fn field_text(node: Node<'_, '_>) -> Option<String> {
    node.text()
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
}

fn truncate_snippet(s: &str, max_chars: usize) -> String {
    let single = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= max_chars {
        single
    } else {
        let head: String = single.chars().take(max_chars).collect();
        format!("{head}...")
    }
}

fn scan_module_actions(
    graph: &ModuleGraph,
    mod_name: &str,
    model: &str,
    model_xml_suffix: &str,
) -> ModuleActionsScan {
    let mut scan = ModuleActionsScan::default();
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
        if !(text.contains("ir.actions.")
            || text.contains("<menuitem")
            || text.contains("<report")
            || text.contains("<act_window")
            || text.contains("ir.ui.menu"))
        {
            continue;
        }
        let Ok(doc) = Document::parse(&text) else {
            continue;
        };
        let canon_path = graph.resolve_file_path(mod_name, rel);

        for node in doc.descendants().filter(|n| n.is_element()) {
            let tag = node.tag_name().name();
            let line = doc.text_pos_at(node.range().start).row as usize;

            match tag {
                "record" => {
                    let raw_id = node.attribute("id").unwrap_or("").trim();
                    if raw_id.is_empty() {
                        continue;
                    }
                    let xmlid = qualify(mod_name, raw_id);
                    let rec_model = node.attribute("model").unwrap_or("").trim();

                    match rec_model {
                        "ir.actions.act_window" => {
                            let mut name = None;
                            let mut res_model = None;
                            let mut binding_model = None;
                            let mut view_mode = None;
                            let mut view_id = None;
                            let mut domain = None;
                            let mut context = None;
                            let mut target = None;
                            let mut groups = None;

                            for ch in node
                                .children()
                                .filter(|c| c.is_element() && c.tag_name().name() == "field")
                            {
                                match ch.attribute("name").unwrap_or("") {
                                    "name" => name = field_text(ch),
                                    "res_model" => res_model = field_text(ch),
                                    "binding_model_id" => {
                                        binding_model =
                                            ch.attribute("ref").map(|r| qualify(mod_name, r.trim()))
                                    }
                                    "view_mode" => view_mode = field_text(ch),
                                    "view_id" => {
                                        view_id =
                                            ch.attribute("ref").map(|r| qualify(mod_name, r.trim()))
                                    }
                                    "domain" => domain = field_text(ch),
                                    "context" => context = field_text(ch),
                                    "target" => target = field_text(ch),
                                    "groups_id" | "group_ids" => {
                                        groups = ch
                                            .attribute("eval")
                                            .map(String::from)
                                            .or_else(|| ch.attribute("ref").map(String::from));
                                    }
                                    _ => {}
                                }
                            }

                            if res_model.as_deref() == Some(model)
                                || matches_model_ref(
                                    binding_model.as_deref(),
                                    model,
                                    model_xml_suffix,
                                )
                            {
                                scan.act_windows.push(ActWindowInfo {
                                    xmlid,
                                    module: mod_name.to_string(),
                                    is_local,
                                    path: canon_path.clone(),
                                    file: rel.clone(),
                                    line,
                                    name,
                                    res_model,
                                    binding_model,
                                    view_mode,
                                    view_id,
                                    domain,
                                    context,
                                    target,
                                    groups,
                                });
                            }
                        }
                        "ir.actions.report" => {
                            let mut name = None;
                            let mut rep_model = None;
                            let mut binding_model = None;
                            let mut report_type = None;
                            let mut report_name = None;
                            let mut report_file = None;
                            let mut print_report_name = None;

                            for ch in node
                                .children()
                                .filter(|c| c.is_element() && c.tag_name().name() == "field")
                            {
                                match ch.attribute("name").unwrap_or("") {
                                    "name" => name = field_text(ch),
                                    "model" => rep_model = field_text(ch),
                                    "binding_model_id" => {
                                        binding_model =
                                            ch.attribute("ref").map(|r| qualify(mod_name, r.trim()))
                                    }
                                    "report_type" => report_type = field_text(ch),
                                    "report_name" => report_name = field_text(ch),
                                    "report_file" => report_file = field_text(ch),
                                    "print_report_name" => print_report_name = field_text(ch),
                                    _ => {}
                                }
                            }

                            if rep_model.as_deref() == Some(model)
                                || matches_model_ref(
                                    binding_model.as_deref(),
                                    model,
                                    model_xml_suffix,
                                )
                            {
                                scan.reports.push(ReportActionInfo {
                                    xmlid,
                                    module: mod_name.to_string(),
                                    is_local,
                                    path: canon_path.clone(),
                                    file: rel.clone(),
                                    line,
                                    name,
                                    model: rep_model,
                                    binding_model,
                                    report_type,
                                    report_name,
                                    report_file,
                                    print_report_name,
                                });
                            }
                        }
                        "ir.actions.server" => {
                            let mut name = None;
                            let mut model_ref = None;
                            let mut binding_model = None;
                            let mut state = None;
                            let mut code_snippet = None;

                            for ch in node
                                .children()
                                .filter(|c| c.is_element() && c.tag_name().name() == "field")
                            {
                                match ch.attribute("name").unwrap_or("") {
                                    "name" => name = field_text(ch),
                                    "model_id" => {
                                        model_ref =
                                            ch.attribute("ref").map(|r| qualify(mod_name, r.trim()))
                                    }
                                    "binding_model_id" => {
                                        binding_model =
                                            ch.attribute("ref").map(|r| qualify(mod_name, r.trim()))
                                    }
                                    "state" => state = field_text(ch),
                                    "code" => {
                                        code_snippet = ch
                                            .text()
                                            .map(|t| truncate_snippet(t, 120))
                                            .filter(|s| !s.is_empty())
                                    }
                                    _ => {}
                                }
                            }

                            if matches_model_ref(model_ref.as_deref(), model, model_xml_suffix)
                                || matches_model_ref(
                                    binding_model.as_deref(),
                                    model,
                                    model_xml_suffix,
                                )
                            {
                                scan.server_actions.push(ServerActionInfo {
                                    xmlid,
                                    module: mod_name.to_string(),
                                    is_local,
                                    path: canon_path.clone(),
                                    file: rel.clone(),
                                    line,
                                    name,
                                    model_ref,
                                    binding_model,
                                    state,
                                    code_snippet,
                                });
                            }
                        }
                        "ir.actions.client" => {
                            let mut name = None;
                            let mut client_tag = None;
                            let mut target = None;
                            let mut context = None;
                            let mut params = None;
                            let mut binding_model = None;

                            for ch in node
                                .children()
                                .filter(|c| c.is_element() && c.tag_name().name() == "field")
                            {
                                match ch.attribute("name").unwrap_or("") {
                                    "name" => name = field_text(ch),
                                    "tag" => client_tag = field_text(ch),
                                    "target" => target = field_text(ch),
                                    "context" => context = field_text(ch),
                                    "params" => {
                                        params = ch
                                            .attribute("eval")
                                            .map(String::from)
                                            .or_else(|| field_text(ch))
                                    }
                                    "binding_model_id" => {
                                        binding_model =
                                            ch.attribute("ref").map(|r| qualify(mod_name, r.trim()))
                                    }
                                    _ => {}
                                }
                            }

                            let mentions_model =
                                matches_model_ref(
                                    binding_model.as_deref(),
                                    model,
                                    model_xml_suffix,
                                ) || context.as_deref().is_some_and(|c| c.contains(model))
                                    || params.as_deref().is_some_and(|p| p.contains(model));
                            if mentions_model {
                                scan.client_actions.push(ClientActionInfo {
                                    xmlid,
                                    module: mod_name.to_string(),
                                    is_local,
                                    path: canon_path.clone(),
                                    file: rel.clone(),
                                    line,
                                    name,
                                    tag: client_tag,
                                    target,
                                    context,
                                });
                            }
                        }
                        "ir.ui.menu" => {
                            let mut name = None;
                            let mut parent = None;
                            let mut action = None;
                            let mut sequence = None;
                            let mut groups = None;

                            for ch in node
                                .children()
                                .filter(|c| c.is_element() && c.tag_name().name() == "field")
                            {
                                match ch.attribute("name").unwrap_or("") {
                                    "name" => name = field_text(ch),
                                    "parent_id" => {
                                        parent =
                                            ch.attribute("ref").map(|r| qualify(mod_name, r.trim()))
                                    }
                                    "action" => {
                                        action = ch
                                            .attribute("ref")
                                            .map(|r| qualify(mod_name, r.trim()));
                                    }
                                    "sequence" => {
                                        sequence = ch
                                            .attribute("eval")
                                            .or_else(|| ch.text())
                                            .and_then(|s| s.trim().parse::<i32>().ok());
                                    }
                                    "groups_id" | "group_ids" => {
                                        groups = ch
                                            .attribute("eval")
                                            .map(String::from)
                                            .or_else(|| ch.attribute("ref").map(String::from));
                                    }
                                    _ => {}
                                }
                            }

                            scan.menus.push(MenuEntryInfo {
                                xmlid,
                                module: mod_name.to_string(),
                                is_local,
                                path: canon_path.clone(),
                                file: rel.clone(),
                                line,
                                name,
                                parent,
                                action,
                                sequence,
                                groups,
                                breadcrumb: Vec::new(),
                            });
                        }
                        _ => {}
                    }
                }
                "act_window" => {
                    let raw_id = node.attribute("id").unwrap_or("").trim();
                    let res_model = node
                        .attribute("res_model")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from);
                    if !raw_id.is_empty() && res_model.as_deref() == Some(model) {
                        scan.act_windows.push(ActWindowInfo {
                            xmlid: qualify(mod_name, raw_id),
                            module: mod_name.to_string(),
                            is_local,
                            path: canon_path.clone(),
                            file: rel.clone(),
                            line,
                            name: node.attribute("name").map(String::from),
                            res_model,
                            binding_model: None,
                            view_mode: node.attribute("view_mode").map(String::from),
                            view_id: node
                                .attribute("view_id")
                                .map(|r| qualify(mod_name, r.trim())),
                            domain: node.attribute("domain").map(String::from),
                            context: node.attribute("context").map(String::from),
                            target: node.attribute("target").map(String::from),
                            groups: node.attribute("groups").map(String::from),
                        });
                    }
                }
                "report" => {
                    let raw_id = node.attribute("id").unwrap_or("").trim();
                    let rep_model = node
                        .attribute("model")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from);
                    if !raw_id.is_empty() && rep_model.as_deref() == Some(model) {
                        scan.reports.push(ReportActionInfo {
                            xmlid: qualify(mod_name, raw_id),
                            module: mod_name.to_string(),
                            is_local,
                            path: canon_path.clone(),
                            file: rel.clone(),
                            line,
                            name: node.attribute("string").map(String::from),
                            model: rep_model,
                            binding_model: None,
                            report_type: node.attribute("report_type").map(String::from),
                            report_name: node.attribute("name").map(String::from),
                            report_file: node.attribute("file").map(String::from),
                            print_report_name: node
                                .attribute("print_report_name")
                                .map(String::from),
                        });
                    }
                }
                "menuitem" => {
                    let raw_id = node.attribute("id").unwrap_or("").trim();
                    if raw_id.is_empty() {
                        continue;
                    }
                    let xmlid = qualify(mod_name, raw_id);
                    let parent = node
                        .attribute("parent")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|r| qualify(mod_name, r));
                    let action = node
                        .attribute("action")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|r| qualify(mod_name, r));
                    let sequence = node
                        .attribute("sequence")
                        .and_then(|s| s.trim().parse::<i32>().ok());
                    let groups = node
                        .attribute("groups")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from);

                    scan.menus.push(MenuEntryInfo {
                        xmlid,
                        module: mod_name.to_string(),
                        is_local,
                        path: canon_path.clone(),
                        file: rel.clone(),
                        line,
                        name: node.attribute("name").map(String::from),
                        parent,
                        action,
                        sequence,
                        groups,
                        breadcrumb: Vec::new(),
                    });
                }
                _ => {}
            }
        }
    }

    scan
}

fn build_breadcrumb(
    menu_id: &str,
    menu_map: &BTreeMap<String, (Option<String>, Option<String>)>,
) -> Vec<String> {
    let mut parts = Vec::new();
    let mut seen = BTreeSet::new();
    let mut cur = Some(menu_id.to_string());
    while let Some(id) = cur {
        if !seen.insert(id.clone()) {
            break;
        }
        let Some((name, parent)) = menu_map.get(&id) else {
            break;
        };
        parts.push(name.clone().unwrap_or_else(|| id.clone()));
        cur = parent.clone();
    }
    parts.reverse();
    parts
}

pub fn inspect_actions(
    graph: &ModuleGraph,
    model: &str,
    scope_module: Option<&str>,
    only_local: bool,
) -> Result<ActionsReport, String> {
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
    let scans: Vec<ModuleActionsScan> = module_names
        .par_iter()
        .map(|name| scan_module_actions(graph, name, model, &model_xml_suffix))
        .collect();

    let mut act_windows = Vec::new();
    let mut reports = Vec::new();
    let mut server_actions = Vec::new();
    let mut client_actions = Vec::new();
    let mut all_menus = Vec::new();

    for s in scans {
        act_windows.extend(s.act_windows);
        reports.extend(s.reports);
        server_actions.extend(s.server_actions);
        client_actions.extend(s.client_actions);
        all_menus.extend(s.menus);
    }

    let menu_lookup: BTreeMap<String, (Option<String>, Option<String>)> = all_menus
        .iter()
        .map(|m| (m.xmlid.clone(), (m.name.clone(), m.parent.clone())))
        .collect();

    let mut action_ids: BTreeSet<String> = BTreeSet::new();
    for a in &act_windows {
        action_ids.insert(a.xmlid.clone());
    }
    for r in &reports {
        action_ids.insert(r.xmlid.clone());
    }
    for s in &server_actions {
        action_ids.insert(s.xmlid.clone());
    }
    for c in &client_actions {
        action_ids.insert(c.xmlid.clone());
    }

    let mut menus: Vec<MenuEntryInfo> = all_menus
        .into_iter()
        .filter(|m| {
            m.action
                .as_deref()
                .is_some_and(|act| action_ids.contains(act))
        })
        .map(|mut m| {
            m.breadcrumb = build_breadcrumb(&m.xmlid, &menu_lookup);
            m
        })
        .collect();

    if only_local {
        menus.retain(|m| m.is_local);
        let kept_menu_actions: BTreeSet<String> =
            menus.iter().filter_map(|m| m.action.clone()).collect();
        act_windows.retain(|a| a.is_local || kept_menu_actions.contains(&a.xmlid));
        reports.retain(|r| r.is_local || kept_menu_actions.contains(&r.xmlid));
        server_actions.retain(|s| s.is_local || kept_menu_actions.contains(&s.xmlid));
        client_actions.retain(|c| c.is_local || kept_menu_actions.contains(&c.xmlid));
    }

    let sort_key = |module: &str, file: &str, line: usize| {
        (
            graph.order_index.get(module).copied().unwrap_or(usize::MAX),
            file.to_string(),
            line,
        )
    };
    act_windows.sort_by_key(|x| sort_key(&x.module, &x.file, x.line));
    reports.sort_by_key(|x| sort_key(&x.module, &x.file, x.line));
    server_actions.sort_by_key(|x| sort_key(&x.module, &x.file, x.line));
    client_actions.sort_by_key(|x| sort_key(&x.module, &x.file, x.line));
    menus.sort_by_key(|x| {
        (
            x.sequence.unwrap_or(10),
            sort_key(&x.module, &x.file, x.line),
        )
    });

    Ok(ActionsReport {
        model: model.to_string(),
        scope_module: scope_module.map(String::from),
        only_local,
        modules_scanned: module_names.len(),
        act_windows,
        reports,
        server_actions,
        client_actions,
        menus,
    })
}

pub fn render_actions_text(r: &ActionsReport) -> String {
    let mut lines = Vec::new();
    let scope = r
        .scope_module
        .as_deref()
        .map(|s| format!(" (scope: {s})"))
        .unwrap_or_default();
    let local_note = if r.only_local { " [only-local]" } else { "" };
    lines.push(format!(
        "Actions for {}{scope}{local_note} | scanned {} modules | {} window | {} report | {} server | {} client | {} menu",
        r.model,
        r.modules_scanned,
        r.act_windows.len(),
        r.reports.len(),
        r.server_actions.len(),
        r.client_actions.len(),
        r.menus.len()
    ));

    if !r.menus.is_empty() {
        lines.push("\nMenus:".to_string());
        for m in &r.menus {
            let tag = if m.is_local { " [local]" } else { "" };
            let grp = m
                .groups
                .as_deref()
                .map(|g| format!(" groups={g}"))
                .unwrap_or_default();
            lines.push(format!(
                "  - [{}]{tag} {} -> {} [{}]{grp} ({}:{})",
                m.module,
                m.breadcrumb.join(" > "),
                m.action.as_deref().unwrap_or("?"),
                m.xmlid,
                m.path,
                m.line
            ));
        }
    }

    if !r.act_windows.is_empty() {
        lines.push("\nWindow actions (ir.actions.act_window):".to_string());
        for a in &r.act_windows {
            let tag = if a.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - [{}]{tag} {} mode={} ({}:{})",
                a.module,
                a.xmlid,
                a.view_mode.as_deref().unwrap_or("?"),
                a.path,
                a.line
            ));
            if let Some(ref vm) = a.view_id {
                lines.push(format!("      view_id: {vm}"));
            }
            if let Some(ref d) = a.domain {
                lines.push(format!("      domain: {d}"));
            }
            if let Some(ref c) = a.context {
                lines.push(format!("      context: {c}"));
            }
        }
    }

    if !r.reports.is_empty() {
        lines.push("\nReports (ir.actions.report):".to_string());
        for rep in &r.reports {
            let tag = if rep.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - [{}]{tag} {} [{}] -> {} ({}:{})",
                rep.module,
                rep.xmlid,
                rep.report_type.as_deref().unwrap_or("?"),
                rep.report_name.as_deref().unwrap_or("?"),
                rep.path,
                rep.line
            ));
        }
    }

    if !r.server_actions.is_empty() {
        lines.push("\nServer actions (ir.actions.server):".to_string());
        for s in &r.server_actions {
            let tag = if s.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - [{}]{tag} {} state={} ({}:{})",
                s.module,
                s.xmlid,
                s.state.as_deref().unwrap_or("?"),
                s.path,
                s.line
            ));
            if let Some(ref code) = s.code_snippet {
                lines.push(format!("      code: {code}"));
            }
        }
    }

    if !r.client_actions.is_empty() {
        lines.push("\nClient actions (ir.actions.client):".to_string());
        for c in &r.client_actions {
            let tag = if c.is_local { " [local]" } else { "" };
            lines.push(format!(
                "  - [{}]{tag} {} tag={} ({}:{})",
                c.module,
                c.xmlid,
                c.tag.as_deref().unwrap_or("?"),
                c.path,
                c.line
            ));
        }
    }

    lines.join("\n")
}
