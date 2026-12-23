use crate::graph::ModuleGraph;
use ignore::WalkBuilder;
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use tree_sitter::{Node, Parser};

#[derive(Debug, Clone, Serialize)]
pub struct RouteInfo {
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    pub class_name: String,
    pub method_name: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<String>,
    pub route_type: String,
    pub auth: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub methods: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub csrf: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub readonly: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cors: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub security_flags: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RouteCollision {
    pub route: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub handlers: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RoutesReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_module: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_prefix: Option<String>,
    pub only_local: bool,
    pub modules_scanned: usize,
    pub routes_count: usize,
    pub collisions_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<RouteInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub collisions: Vec<RouteCollision>,
}

#[derive(Debug, Clone)]
pub struct RoutesQuery<'a> {
    pub scope_module: Option<&'a str>,
    pub path_prefix: Option<&'a str>,
    pub only_local: bool,
}

fn walk_controller_py_files(mod_path: &Path) -> Vec<PathBuf> {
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

fn extract_str(node: Node<'_>, src: &[u8]) -> Option<String> {
    if node.kind() != "string" && node.kind() != "concatenated_string" {
        return None;
    }
    if node.kind() == "concatenated_string" {
        let mut out = String::new();
        let mut c = node.walk();
        for ch in node.named_children(&mut c) {
            if let Some(s) = extract_str(ch, src) {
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

fn extract_str_list(node: Node<'_>, src: &[u8]) -> Vec<String> {
    if let Some(s) = extract_str(node, src) {
        return vec![s];
    }
    let mut out = Vec::new();
    if node.kind() == "list" || node.kind() == "tuple" {
        let mut c = node.walk();
        for ch in node.named_children(&mut c) {
            if let Some(s) = extract_str(ch, src) {
                out.push(s);
            }
        }
    }
    out
}

fn extract_bool(node: Node<'_>) -> Option<bool> {
    match node.kind() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn scan_module_routes(graph: &ModuleGraph, mod_name: &str) -> Vec<RouteInfo> {
    let Some(info) = graph.modules.get(mod_name) else {
        return Vec::new();
    };
    let mut out = Vec::new();

    for py_file in walk_controller_py_files(&info.path) {
        let Ok(src) = fs::read_to_string(&py_file) else {
            continue;
        };
        if !src.contains("route") {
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

        let mut root_cursor = tree.root_node().walk();
        for top in tree.root_node().named_children(&mut root_cursor) {
            let class_node = if top.kind() == "class_definition" {
                Some(top)
            } else if top.kind() == "decorated_definition" {
                top.child_by_field_name("definition")
                    .filter(|d| d.kind() == "class_definition")
            } else {
                None
            };
            let Some(cls) = class_node else { continue };
            let class_name = cls
                .child_by_field_name("name")
                .and_then(|n| n.utf8_text(bytes).ok())
                .unwrap_or("Controller")
                .to_string();
            let Some(body) = cls.child_by_field_name("body") else {
                continue;
            };

            let mut bc = body.walk();
            for member in body.named_children(&mut bc) {
                if member.kind() != "decorated_definition" {
                    continue;
                }
                let Some(def) = member
                    .child_by_field_name("definition")
                    .filter(|d| d.kind() == "function_definition")
                else {
                    continue;
                };
                let method_name = def
                    .child_by_field_name("name")
                    .and_then(|n| n.utf8_text(bytes).ok())
                    .unwrap_or("")
                    .to_string();

                let mut mc = member.walk();
                for sub in member.named_children(&mut mc) {
                    if sub.kind() != "decorator" {
                        continue;
                    }
                    let Some(call) = sub.named_child(0).filter(|n| n.kind() == "call") else {
                        continue;
                    };
                    let fn_text = call
                        .child_by_field_name("function")
                        .and_then(|n| n.utf8_text(bytes).ok())
                        .unwrap_or("");
                    if fn_text != "http.route" && fn_text != "route" {
                        continue;
                    }

                    let mut routes = Vec::new();
                    let mut route_type = "http".to_string();
                    let mut auth = "user".to_string();
                    let mut methods = Vec::new();
                    let mut csrf = None;
                    let mut readonly = None;
                    let mut cors = None;

                    if let Some(args) = call.child_by_field_name("arguments") {
                        let mut ac = args.walk();
                        let mut pos_idx = 0usize;
                        for arg in args.named_children(&mut ac) {
                            if arg.kind() == "keyword_argument" {
                                let Some(k) = arg
                                    .child_by_field_name("name")
                                    .and_then(|n| n.utf8_text(bytes).ok())
                                else {
                                    continue;
                                };
                                let Some(v) = arg.child_by_field_name("value") else {
                                    continue;
                                };
                                match k {
                                    "route" => routes.extend(extract_str_list(v, bytes)),
                                    "type" => {
                                        if let Some(s) = extract_str(v, bytes) {
                                            route_type = s;
                                        }
                                    }
                                    "auth" => {
                                        if let Some(s) = extract_str(v, bytes) {
                                            auth = s;
                                        }
                                    }
                                    "methods" => methods = extract_str_list(v, bytes),
                                    "csrf" => csrf = extract_bool(v),
                                    "readonly" => readonly = extract_bool(v),
                                    "cors" => cors = extract_str(v, bytes),
                                    _ => {}
                                }
                            } else if arg.kind() != "comment" {
                                if pos_idx == 0 {
                                    routes.extend(extract_str_list(arg, bytes));
                                }
                                pos_idx += 1;
                            }
                        }
                    }

                    let mut security_flags = Vec::new();
                    if auth == "public" || auth == "none" {
                        security_flags.push("public_auth".to_string());
                    }
                    if csrf == Some(false) {
                        security_flags.push("csrf_disabled".to_string());
                    }

                    out.push(RouteInfo {
                        module: mod_name.to_string(),
                        is_local: info.is_local,
                        path: canon.clone(),
                        file: rel.clone(),
                        line: sub.start_position().row + 1,
                        class_name: class_name.clone(),
                        method_name: method_name.clone(),
                        routes,
                        route_type,
                        auth,
                        methods,
                        csrf,
                        readonly,
                        cors,
                        security_flags,
                    });
                }
            }
        }
    }

    out
}

pub fn inspect_routes(
    graph: &ModuleGraph,
    query: &RoutesQuery<'_>,
) -> Result<RoutesReport, String> {
    let module_names: Vec<String> = if let Some(scope) = query.scope_module {
        graph
            .deps_report(scope)?
            .search_universe
            .into_iter()
            .map(|m| m.name)
            .collect()
    } else {
        graph.load_order.clone()
    };

    let mut routes: Vec<RouteInfo> = module_names
        .par_iter()
        .flat_map(|name| scan_module_routes(graph, name))
        .collect();

    routes.sort_by_key(|r| {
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

    // Build collisions across the FULL scanned route set before --only-local filtering
    let mut by_url: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for r in &routes {
        for url in &r.routes {
            by_url.entry(url.clone()).or_default().push(format!(
                "{}.{} ({}:{})",
                r.module, r.method_name, r.file, r.line
            ));
        }
    }

    if query.only_local {
        routes.retain(|r| r.is_local);
    }
    if let Some(prefix) = query.path_prefix {
        routes.retain(|r| {
            r.routes
                .iter()
                .any(|u| u.starts_with(prefix) || u.contains(prefix))
        });
    }

    let active_urls: BTreeSet<String> = routes
        .iter()
        .flat_map(|r| r.routes.iter().cloned())
        .collect();

    let collisions: Vec<RouteCollision> = by_url
        .into_iter()
        .filter(|(url, handlers)| handlers.len() > 1 && active_urls.contains(url))
        .map(|(route, handlers)| RouteCollision { route, handlers })
        .collect();

    Ok(RoutesReport {
        scope_module: query.scope_module.map(String::from),
        path_prefix: query.path_prefix.map(String::from),
        only_local: query.only_local,
        modules_scanned: module_names.len(),
        routes_count: routes.len(),
        collisions_count: collisions.len(),
        routes,
        collisions,
    })
}

pub fn render_routes_text(r: &RoutesReport) -> String {
    let mut lines = Vec::new();
    let local_note = if r.only_local {
        " [only-local; pass --all for full workspace]"
    } else {
        ""
    };
    lines.push(format!(
        "Routes{local_note} | scanned {} modules | {} route(s) | {} collision(s)",
        r.modules_scanned, r.routes_count, r.collisions_count
    ));

    for rt in &r.routes {
        let tag = if rt.is_local { " [local]" } else { "" };
        let methods = if rt.methods.is_empty() {
            "ANY".to_string()
        } else {
            rt.methods.join(",")
        };
        let flags = if rt.security_flags.is_empty() {
            String::new()
        } else {
            format!(" [{}]", rt.security_flags.join(", "))
        };
        let ro = if rt.readonly == Some(true) {
            " readonly"
        } else {
            ""
        };
        lines.push(format!(
            "  - [{}]{tag} {} [{}] auth={} type={}{ro}{flags} -> {}.{} ({}:{})",
            rt.module,
            rt.routes.join(", "),
            methods,
            rt.auth,
            rt.route_type,
            rt.class_name,
            rt.method_name,
            rt.path,
            rt.line
        ));
    }

    if !r.collisions.is_empty() {
        lines.push("\nCollisions / overrides:".to_string());
        for c in &r.collisions {
            lines.push(format!("  - {} -> {}", c.route, c.handlers.join(" | ")));
        }
    }

    lines.join("\n")
}
