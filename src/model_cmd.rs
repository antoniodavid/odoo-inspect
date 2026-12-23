use crate::graph::ModuleGraph;
use clap::ValueEnum;
use ignore::WalkBuilder;
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use tree_sitter::{Node, Parser};

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum ModelSection {
    Fields,
    Methods,
    Constraints,
    Acls,
}

#[derive(Debug, Clone, Serialize)]
pub struct FieldInfo {
    pub name: String,
    pub field_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comodel_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compute: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inverse: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub readonly: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groups: Option<String>,
    pub selection_add: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracking: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check_company: Option<bool>,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct MethodInfo {
    pub name: String,
    pub params: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub decorators: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub decorator_targets: Vec<String>,
    pub calls_super: bool,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConstraintInfo {
    pub name: String,
    pub kind: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelContribution {
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    pub class_name: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub base_classes: Vec<String>,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub methods_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub constraints_count: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub methods: Vec<MethodInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<ConstraintInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AclRow {
    pub module: String,
    pub is_local: bool,
    pub path: String,
    pub file: String,
    pub line: usize,
    pub id: String,
    pub model_id: String,
    pub group_id: String,
    pub permissions: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelReport {
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_module: Option<String>,
    pub only_local: bool,
    pub modules_scanned: usize,
    pub contributions_count: usize,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub contributions: Vec<ModelContribution>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub acl_rows: Vec<AclRow>,
}

pub fn apply_model_filter(report: &mut ModelReport, sections: &[ModelSection], summary: bool) {
    if !summary && sections.is_empty() {
        return;
    }
    let keep_fields = !summary && sections.contains(&ModelSection::Fields);
    let keep_methods = !summary && sections.contains(&ModelSection::Methods);
    let keep_constraints = !summary && sections.contains(&ModelSection::Constraints);
    let keep_acls = !summary && sections.contains(&ModelSection::Acls);

    for c in &mut report.contributions {
        if !keep_fields {
            if !c.fields.is_empty() {
                c.fields_count = Some(c.fields.len());
            }
            c.fields.clear();
        }
        if !keep_methods {
            if !c.methods.is_empty() {
                c.methods_count = Some(c.methods.len());
            }
            c.methods.clear();
        }
        if !keep_constraints {
            if !c.constraints.is_empty() {
                c.constraints_count = Some(c.constraints.len());
            }
            c.constraints.clear();
        }
    }
    if !keep_acls {
        report.acl_rows.clear();
    }
}

#[derive(Debug, Clone)]
pub struct ModelQuery<'a> {
    pub model: &'a str,
    pub scope_module: Option<&'a str>,
    pub limit: usize,
    pub include_tests: bool,
    pub only_local: bool,
}

pub fn inspect_model(graph: &ModuleGraph, query: &ModelQuery<'_>) -> Result<ModelReport, String> {
    let module_names: Vec<String> = if let Some(scope) = query.scope_module {
        let deps = graph.deps_report(scope)?;
        deps.search_universe.into_iter().map(|m| m.name).collect()
    } else {
        graph.load_order.clone()
    };
    inspect_model_in_modules(graph, query, &module_names)
}

pub fn inspect_model_in_modules(
    graph: &ModuleGraph,
    query: &ModelQuery<'_>,
    module_names: &[String],
) -> Result<ModelReport, String> {
    let mut targets: Vec<(String, PathBuf)> = Vec::new();
    for name in module_names {
        if let Some(info) = graph.modules.get(name) {
            targets.push((info.name.clone(), info.path.clone()));
        }
    }

    let model_name = query.model;
    let include_tests = query.include_tests;
    let model_xml_suffix = format!("model_{}", model_name.replace('.', "_"));

    let scanned: Vec<(Vec<ModelContribution>, Vec<AclRow>)> = targets
        .par_iter()
        .map(|(mod_name, mod_path)| {
            let contribs = scan_module_models(mod_name, mod_path, model_name, include_tests);
            let acls = scan_module_acls(mod_name, mod_path, model_name, &model_xml_suffix);
            (contribs, acls)
        })
        .collect();

    let mut contributions = Vec::new();
    let mut acl_rows = Vec::new();
    for (c, a) in scanned {
        contributions.extend(c);
        acl_rows.extend(a);
    }

    for c in &mut contributions {
        c.is_local = graph.is_local_module(&c.module);
        c.path = graph.resolve_file_path(&c.module, &c.file);
    }
    for a in &mut acl_rows {
        a.is_local = graph.is_local_module(&a.module);
        a.path = graph.resolve_file_path(&a.module, &a.file);
    }

    if query.only_local {
        contributions.retain(|c| c.is_local);
        acl_rows.retain(|a| a.is_local);
    }

    contributions.sort_by_key(|c| {
        (
            graph
                .order_index
                .get(&c.module)
                .copied()
                .unwrap_or(usize::MAX),
            c.file.clone(),
            c.line,
        )
    });
    acl_rows.sort_by_key(|a| {
        (
            graph
                .order_index
                .get(&a.module)
                .copied()
                .unwrap_or(usize::MAX),
            a.file.clone(),
            a.line,
        )
    });

    let contributions_count = contributions.len();
    let truncated = contributions_count > query.limit;
    if truncated {
        contributions.truncate(query.limit);
    }

    Ok(ModelReport {
        model: model_name.to_string(),
        scope_module: query.scope_module.map(String::from),
        only_local: query.only_local,
        modules_scanned: targets.len(),
        contributions_count,
        truncated,
        contributions,
        acl_rows,
    })
}

pub fn collect_all_model_names(graph: &ModuleGraph, module_names: &[String]) -> BTreeSet<String> {
    let targets: Vec<PathBuf> = module_names
        .iter()
        .filter_map(|n| graph.modules.get(n).map(|m| m.path.clone()))
        .collect();

    targets
        .par_iter()
        .flat_map(|mod_path| {
            let mut found = Vec::new();
            for py_file in walk_py_files(mod_path, false) {
                if let Ok(src) = fs::read_to_string(&py_file) {
                    found.extend(extract_declared_model_names(&src));
                }
            }
            found
        })
        .collect::<BTreeSet<String>>()
}

#[derive(Debug, Clone, Default)]
pub struct ModelSchema {
    pub fields: BTreeMap<String, Option<String>>,
    pub inherits: BTreeSet<String>,
    pub delegates: Vec<(String, String)>,
}

pub fn collect_model_schemas(
    graph: &ModuleGraph,
    module_names: &[String],
) -> BTreeMap<String, ModelSchema> {
    let targets: Vec<PathBuf> = module_names
        .iter()
        .filter_map(|n| graph.modules.get(n).map(|m| m.path.clone()))
        .collect();

    let entries: Vec<(String, ModelSchema)> = targets
        .par_iter()
        .flat_map(|mod_path| {
            let mut out = Vec::new();
            for py_file in walk_py_files(mod_path, false) {
                let Ok(src) = fs::read_to_string(&py_file) else {
                    continue;
                };
                if !src.contains("_name") && !src.contains("_inherit") {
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
                let bytes = src.as_bytes();
                walk_classes(tree.root_node(), &mut |class_node| {
                    let Some(body) = class_node.child_by_field_name("body") else {
                        return;
                    };
                    let (model_name, inherits, delegates) = read_class_model_meta(body, bytes);
                    let cls_models: Vec<String> = if let Some(ref n) = model_name {
                        vec![n.clone()]
                    } else {
                        inherits.clone()
                    };
                    if cls_models.is_empty() {
                        return;
                    }
                    let (fields, _, _) = read_class_members(body, bytes);
                    for m in cls_models {
                        let mut schema = ModelSchema::default();
                        for f in &fields {
                            schema.fields.insert(f.name.clone(), f.comodel_name.clone());
                        }
                        if model_name.as_deref() == Some(m.as_str()) {
                            for inh in &inherits {
                                if inh != &m {
                                    schema.inherits.insert(inh.clone());
                                }
                            }
                            schema.delegates.extend(delegates.iter().cloned());
                        } else {
                            // Extension class inheriting multiple mixins: inherit fields from sibling entries
                            for inh in &inherits {
                                if inh != &m {
                                    schema.inherits.insert(inh.clone());
                                }
                            }
                            schema.delegates.extend(delegates.iter().cloned());
                        }
                        out.push((m, schema));
                    }
                });
            }
            out
        })
        .collect();

    let mut merged: BTreeMap<String, ModelSchema> = BTreeMap::new();
    for (m, s) in entries {
        let dst = merged.entry(m).or_default();
        for (fname, comodel) in s.fields {
            dst.fields
                .entry(fname)
                .and_modify(|existing| {
                    if existing.is_none() && comodel.is_some() {
                        *existing = comodel.clone();
                    }
                })
                .or_insert(comodel);
        }
        dst.inherits.extend(s.inherits);
        for d in s.delegates {
            if !dst.delegates.contains(&d) {
                dst.delegates.push(d);
            }
        }
    }
    merged
}

pub fn resolve_effective_fields(
    schemas: &BTreeMap<String, ModelSchema>,
    model: &str,
) -> Option<BTreeMap<String, Option<String>>> {
    if !schemas.contains_key(model) {
        return None;
    }
    let mut result: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut visited = BTreeSet::new();
    let mut stack = vec![model.to_string()];

    while let Some(cur) = stack.pop() {
        if !visited.insert(cur.clone()) {
            continue;
        }
        let Some(schema) = schemas.get(&cur) else {
            continue;
        };
        for (fname, comodel) in &schema.fields {
            result
                .entry(fname.clone())
                .and_modify(|existing| {
                    if existing.is_none() && comodel.is_some() {
                        *existing = comodel.clone();
                    }
                })
                .or_insert_with(|| comodel.clone());
        }
        for inh in &schema.inherits {
            if !visited.contains(inh) {
                stack.push(inh.clone());
            }
        }
        for (del_model, _del_field) in &schema.delegates {
            if !visited.contains(del_model) {
                stack.push(del_model.clone());
            }
        }
    }

    for magic in [
        "id",
        "display_name",
        "create_uid",
        "create_date",
        "write_uid",
        "write_date",
        "__last_update",
    ] {
        result.entry(magic.to_string()).or_insert(None);
    }
    Some(result)
}

#[derive(Debug, Clone)]
pub struct CrossModelReactiveHit {
    pub module: String,
    pub model: String,
    pub file: String,
    pub line: usize,
    pub class_name: String,
    pub name: String,
    pub reasons: Vec<String>,
    pub decorators: Vec<String>,
}

pub fn collect_relational_fields_to_model(
    graph: &ModuleGraph,
    module_names: &[String],
    target_model: &str,
) -> BTreeMap<String, BTreeSet<String>> {
    let targets: Vec<PathBuf> = module_names
        .iter()
        .filter_map(|n| graph.modules.get(n).map(|m| m.path.clone()))
        .collect();

    let pairs: Vec<(String, String)> = targets
        .par_iter()
        .flat_map(|mod_path| {
            let mut found = Vec::new();
            for py_file in walk_py_files(mod_path, false) {
                let Ok(src) = fs::read_to_string(&py_file) else {
                    continue;
                };
                if !src.contains(target_model)
                    || !src.contains("fields.")
                    || !(src.contains("One2many")
                        || src.contains("Many2one")
                        || src.contains("Many2many"))
                {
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
                let bytes = src.as_bytes();
                walk_classes(tree.root_node(), &mut |class_node| {
                    let Some(body) = class_node.child_by_field_name("body") else {
                        return;
                    };
                    let (model_name, inherits, _) = read_class_model_meta(body, bytes);
                    let cls_models: Vec<String> = if let Some(n) = model_name {
                        vec![n]
                    } else {
                        inherits
                    };
                    if cls_models.is_empty() {
                        return;
                    }
                    let (fields, _, _) = read_class_members(body, bytes);
                    for f in fields {
                        if f.comodel_name.as_deref() == Some(target_model) {
                            for m in &cls_models {
                                found.push((m.clone(), f.name.clone()));
                            }
                        }
                    }
                });
            }
            found
        })
        .collect();

    let mut map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (model_name, field_name) in pairs {
        map.entry(model_name).or_default().insert(field_name);
    }
    map
}

pub fn collect_cross_model_reactives(
    graph: &ModuleGraph,
    module_names: &[String],
    target_model: &str,
    field: &str,
    rel_fields_by_model: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<CrossModelReactiveHit> {
    let all_rel_names: BTreeSet<&str> = rel_fields_by_model
        .values()
        .flat_map(|s| s.iter().map(String::as_str))
        .collect();
    if all_rel_names.is_empty() {
        return Vec::new();
    }

    let targets: Vec<(String, PathBuf)> = module_names
        .iter()
        .filter_map(|n| {
            graph
                .modules
                .get(n)
                .map(|m| (m.name.clone(), m.path.clone()))
        })
        .collect();
    let needle = format!(".{field}");

    targets
        .par_iter()
        .flat_map(|(mod_name, mod_path)| {
            let mut hits = Vec::new();
            for py_file in walk_py_files(mod_path, false) {
                let Ok(src) = fs::read_to_string(&py_file) else {
                    continue;
                };
                if !src.contains(&needle)
                    || !(src.contains("depends")
                        || src.contains("constrains")
                        || src.contains("onchange"))
                {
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
                    .strip_prefix(mod_path)
                    .unwrap_or(&py_file)
                    .to_string_lossy()
                    .replace('\\', "/");
                let bytes = src.as_bytes();
                walk_classes(tree.root_node(), &mut |class_node| {
                    let Some(body) = class_node.child_by_field_name("body") else {
                        return;
                    };
                    let (model_name, inherits, _) = read_class_model_meta(body, bytes);
                    let cls_models: Vec<String> = if let Some(n) = model_name {
                        vec![n]
                    } else {
                        inherits
                    };
                    let Some(primary_model) =
                        cls_models.iter().find(|m| m.as_str() != target_model)
                    else {
                        return;
                    };
                    let class_name = class_node
                        .child_by_field_name("name")
                        .and_then(|n| n.utf8_text(bytes).ok())
                        .unwrap_or("Unknown")
                        .to_string();
                    let (_, methods, _) = read_class_members(body, bytes);
                    for m in methods {
                        let mut reasons = Vec::new();
                        for dep in &m.decorator_targets {
                            let segs: Vec<&str> = dep.split('.').collect();
                            if segs.len() < 2 {
                                continue;
                            }
                            let matched = (1..segs.len()).any(|i| {
                                if segs[i] != field {
                                    return false;
                                }
                                let prev = segs[i - 1];
                                if i == 1 {
                                    cls_models.iter().any(|cm| {
                                        rel_fields_by_model
                                            .get(cm)
                                            .is_some_and(|s| s.contains(prev))
                                    })
                                } else {
                                    all_rel_names.contains(prev)
                                }
                            });
                            if matched {
                                reasons.push(format!("decorator({dep})"));
                            }
                        }
                        if !reasons.is_empty() {
                            reasons.sort();
                            reasons.dedup();
                            hits.push(CrossModelReactiveHit {
                                module: mod_name.clone(),
                                model: primary_model.clone(),
                                file: rel.clone(),
                                line: m.line,
                                class_name: class_name.clone(),
                                name: m.name,
                                reasons,
                                decorators: m.decorators,
                            });
                        }
                    }
                });
            }
            hits
        })
        .collect()
}

fn scan_module_models(
    mod_name: &str,
    mod_path: &Path,
    target_model: &str,
    include_tests: bool,
) -> Vec<ModelContribution> {
    let mut results = Vec::new();
    for py_file in walk_py_files(mod_path, include_tests) {
        let Ok(src) = fs::read_to_string(&py_file) else {
            continue;
        };
        if !src.contains(target_model) {
            continue;
        }
        let rel = py_file
            .strip_prefix(mod_path)
            .unwrap_or(&py_file)
            .to_string_lossy()
            .replace('\\', "/");
        results.extend(parse_model_contributions(
            mod_name,
            &rel,
            &src,
            target_model,
        ));
    }
    results
}

fn walk_py_files(mod_path: &Path, include_tests: bool) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let walker = WalkBuilder::new(mod_path)
        .hidden(true)
        .git_ignore(true)
        .filter_entry(move |entry| {
            if entry.depth() == 0 {
                return true;
            }
            let name = entry.file_name().to_str().unwrap_or("");
            if name == "__pycache__" || name == "static" || name == "migrations" {
                return false;
            }
            if !include_tests && name == "tests" {
                return false;
            }
            true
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

fn extract_declared_model_names(src: &str) -> Vec<String> {
    let mut parser = Parser::new();
    let lang = tree_sitter_python::LANGUAGE.into();
    if parser.set_language(&lang).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(src, None) else {
        return Vec::new();
    };
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    walk_classes(tree.root_node(), &mut |class_node| {
        if let Some(body) = class_node.child_by_field_name("body") {
            let (name, inherits, _) = read_class_model_meta(body, bytes);
            if let Some(n) = name {
                out.push(n);
            }
            out.extend(inherits);
        }
    });
    out
}

fn parse_model_contributions(
    mod_name: &str,
    rel_file: &str,
    src: &str,
    target_model: &str,
) -> Vec<ModelContribution> {
    let mut parser = Parser::new();
    let lang = tree_sitter_python::LANGUAGE.into();
    if parser.set_language(&lang).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(src, None) else {
        return Vec::new();
    };
    let bytes = src.as_bytes();
    let mut results = Vec::new();

    walk_classes(tree.root_node(), &mut |class_node| {
        let Some(body) = class_node.child_by_field_name("body") else {
            return;
        };
        let (model_name, inherits, delegates) = read_class_model_meta(body, bytes);
        let matches_name = model_name.as_deref() == Some(target_model);
        let matches_inherit = inherits.iter().any(|i| i == target_model);
        let matches_delegate = delegates.iter().any(|(m, _)| m == target_model);
        if !matches_name && !matches_inherit && !matches_delegate {
            return;
        }

        let kind = if matches_name && matches_inherit {
            "prototype"
        } else if matches_name {
            "definition"
        } else if matches_inherit {
            "extension"
        } else {
            "delegation"
        }
        .to_string();

        let class_name = class_node
            .child_by_field_name("name")
            .and_then(|n| n.utf8_text(bytes).ok())
            .unwrap_or("Unknown")
            .to_string();

        let base_classes = read_base_classes(class_node, bytes);
        let (fields, methods, constraints) = read_class_members(body, bytes);

        results.push(ModelContribution {
            module: mod_name.to_string(),
            is_local: false,
            path: String::new(),
            file: rel_file.to_string(),
            line: class_node.start_position().row + 1,
            class_name,
            base_classes,
            kind,
            fields_count: None,
            methods_count: None,
            constraints_count: None,
            fields,
            methods,
            constraints,
        });
    });

    results
}

fn walk_classes<F: FnMut(Node<'_>)>(node: Node<'_>, cb: &mut F) {
    if node.kind() == "class_definition" {
        cb(node);
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "decorated_definition" {
            if let Some(def) = child.child_by_field_name("definition") {
                if def.kind() == "class_definition" {
                    cb(def);
                }
            }
        } else if child.kind() == "class_definition" {
            cb(child);
        }
    }
}

fn read_base_classes(class_node: Node<'_>, src: &[u8]) -> Vec<String> {
    let mut bases = Vec::new();
    let Some(arg_list) = class_node.child_by_field_name("superclasses") else {
        return bases;
    };
    let mut cursor = arg_list.walk();
    for child in arg_list.named_children(&mut cursor) {
        if let Ok(t) = child.utf8_text(src) {
            bases.push(t.to_string());
        }
    }
    bases
}

fn read_class_model_meta(
    body: Node<'_>,
    src: &[u8],
) -> (Option<String>, Vec<String>, Vec<(String, String)>) {
    let mut name = None;
    let mut inherits = Vec::new();
    let mut delegates = Vec::new();

    let mut cursor = body.walk();
    for child in body.named_children(&mut cursor) {
        let stmt = if child.kind() == "expression_statement" {
            child.named_child(0)
        } else {
            None
        };
        let Some(stmt) = stmt else { continue };
        if stmt.kind() != "assignment" {
            continue;
        }
        let Some(lhs) = stmt.child_by_field_name("left") else {
            continue;
        };
        let Some(rhs) = stmt.child_by_field_name("right") else {
            continue;
        };
        let Ok(attr) = lhs.utf8_text(src) else {
            continue;
        };
        match attr {
            "_name" => {
                name = extract_string_literal(rhs, src);
            }
            "_inherit" => {
                if let Some(s) = extract_string_literal(rhs, src) {
                    inherits.push(s);
                } else {
                    inherits.extend(extract_string_list_literal(rhs, src));
                }
            }
            "_inherits" if rhs.kind() == "dictionary" => {
                let mut dc = rhs.walk();
                for pair in rhs.named_children(&mut dc) {
                    if pair.kind() == "pair" {
                        if let (Some(k), Some(v)) = (
                            pair.child_by_field_name("key"),
                            pair.child_by_field_name("value"),
                        ) {
                            if let (Some(ks), Some(vs)) = (
                                extract_string_literal(k, src),
                                extract_string_literal(v, src),
                            ) {
                                delegates.push((ks, vs));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    (name, inherits, delegates)
}

fn read_class_members(
    body: Node<'_>,
    src: &[u8],
) -> (Vec<FieldInfo>, Vec<MethodInfo>, Vec<ConstraintInfo>) {
    let mut fields = Vec::new();
    let mut methods = Vec::new();
    let mut constraints = Vec::new();

    let mut cursor = body.walk();
    for child in body.named_children(&mut cursor) {
        match child.kind() {
            "function_definition" => {
                if let Some(m) = parse_method(child, Vec::new(), Vec::new(), src) {
                    methods.push(m);
                }
            }
            "decorated_definition" => {
                let mut decs = Vec::new();
                let mut dec_targets = Vec::new();
                let mut dc = child.walk();
                for sub in child.named_children(&mut dc) {
                    if sub.kind() == "decorator" {
                        if let Ok(t) = sub.utf8_text(src) {
                            decs.push(t.lines().next().unwrap_or(t).trim().to_string());
                        }
                        dec_targets.extend(extract_decorator_targets(sub, src));
                    }
                }
                if let Some(def) = child.child_by_field_name("definition") {
                    if def.kind() == "function_definition" {
                        if let Some(m) = parse_method(def, decs, dec_targets, src) {
                            methods.push(m);
                        }
                    }
                }
            }
            "expression_statement" => {
                let Some(assign) = child.named_child(0) else {
                    continue;
                };
                if assign.kind() != "assignment" {
                    continue;
                }
                let (Some(lhs), Some(rhs)) = (
                    assign.child_by_field_name("left"),
                    assign.child_by_field_name("right"),
                ) else {
                    continue;
                };
                let Ok(attr_name) = lhs.utf8_text(src) else {
                    continue;
                };
                if attr_name == "_sql_constraints" {
                    constraints.extend(parse_legacy_sql_constraints(rhs, src));
                } else if rhs.kind() == "call" {
                    let call_fn = rhs
                        .child_by_field_name("function")
                        .and_then(|n| n.utf8_text(src).ok())
                        .unwrap_or("");
                    if let Some(ftype) = call_fn.strip_prefix("fields.") {
                        fields.push(parse_field(attr_name, ftype, rhs, src));
                    } else if call_fn == "models.Constraint" || call_fn == "models.Index" {
                        constraints.push(ConstraintInfo {
                            name: attr_name.to_string(),
                            kind: call_fn.to_string(),
                            line: assign.start_position().row + 1,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    (fields, methods, constraints)
}

fn parse_method(
    def: Node<'_>,
    decorators: Vec<String>,
    decorator_targets: Vec<String>,
    src: &[u8],
) -> Option<MethodInfo> {
    let name = def
        .child_by_field_name("name")?
        .utf8_text(src)
        .ok()?
        .to_string();
    let params = def
        .child_by_field_name("parameters")
        .and_then(|n| n.utf8_text(src).ok())
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|| "()".to_string());
    let calls_super = def
        .child_by_field_name("body")
        .map(|b| body_calls_super(b, src))
        .unwrap_or(false);
    Some(MethodInfo {
        name,
        params,
        decorators,
        decorator_targets,
        calls_super,
        line: def.start_position().row + 1,
    })
}

fn extract_decorator_targets(decorator_node: Node<'_>, src: &[u8]) -> Vec<String> {
    let mut targets = Vec::new();
    let Some(call) = decorator_node.named_child(0) else {
        return targets;
    };
    if call.kind() != "call" {
        return targets;
    }
    let fn_text = call
        .child_by_field_name("function")
        .and_then(|n| n.utf8_text(src).ok())
        .unwrap_or("");
    if !matches!(
        fn_text,
        "api.depends" | "api.constrains" | "api.onchange" | "depends" | "constrains" | "onchange"
    ) {
        return targets;
    }
    if let Some(args) = call.child_by_field_name("arguments") {
        let mut cursor = args.walk();
        for arg in args.named_children(&mut cursor) {
            if let Some(s) = extract_string_literal(arg, src) {
                targets.push(s);
            }
        }
    }
    targets
}

fn body_calls_super(node: Node<'_>, src: &[u8]) -> bool {
    if node.kind() == "call" {
        if let Some(func) = node.child_by_field_name("function") {
            if func.kind() == "identifier" && func.utf8_text(src).ok() == Some("super") {
                return true;
            }
            if func.kind() == "attribute" {
                if let Some(obj) = func.child_by_field_name("object") {
                    if obj.kind() == "call" {
                        if let Some(inner_fn) = obj.child_by_field_name("function") {
                            if inner_fn.kind() == "identifier"
                                && inner_fn.utf8_text(src).ok() == Some("super")
                            {
                                return true;
                            }
                        }
                    }
                }
            }
        }
    }
    // Do not descend into nested class definitions (nested functions like helpers/lambdas are still inside the method)
    if node.kind() == "class_definition" {
        return false;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if body_calls_super(child, src) {
            return true;
        }
    }
    false
}

fn parse_field(name: &str, field_type: &str, call: Node<'_>, src: &[u8]) -> FieldInfo {
    let mut comodel_name = None;
    let mut compute = None;
    let mut inverse = None;
    let mut search = None;
    let mut related = None;
    let mut store = None;
    let mut required = None;
    let mut readonly = None;
    let mut groups = None;
    let mut selection_add = false;
    let mut tracking = None;
    let mut check_company = None;

    let is_relational = matches!(field_type, "Many2one" | "One2many" | "Many2many");
    if let Some(args) = call.child_by_field_name("arguments") {
        let mut cursor = args.walk();
        let mut positional_idx = 0;
        for arg in args.named_children(&mut cursor) {
            if arg.kind() == "keyword_argument" {
                let Some(k) = arg
                    .child_by_field_name("name")
                    .and_then(|n| n.utf8_text(src).ok())
                else {
                    continue;
                };
                let Some(v) = arg.child_by_field_name("value") else {
                    continue;
                };
                match k {
                    "comodel_name" => comodel_name = extract_string_literal(v, src),
                    "compute" => compute = extract_string_literal(v, src),
                    "inverse" => inverse = extract_string_literal(v, src),
                    "search" => search = extract_string_literal(v, src),
                    "related" => related = extract_string_literal(v, src),
                    "store" => store = extract_bool_literal(v),
                    "required" => required = extract_bool_literal(v),
                    "readonly" => readonly = extract_bool_literal(v),
                    "groups" => groups = extract_string_literal(v, src),
                    "selection_add" => selection_add = true,
                    "tracking" => {
                        tracking = extract_bool_literal(v).or(Some(true));
                    }
                    "check_company" => check_company = extract_bool_literal(v),
                    _ => {}
                }
            } else if arg.kind() != "comment" {
                if positional_idx == 0 && is_relational && comodel_name.is_none() {
                    comodel_name = extract_string_literal(arg, src);
                }
                positional_idx += 1;
            }
        }
    }

    FieldInfo {
        name: name.to_string(),
        field_type: field_type.to_string(),
        comodel_name,
        compute,
        inverse,
        search,
        related,
        store,
        required,
        readonly,
        groups,
        selection_add,
        tracking,
        check_company,
        line: call.start_position().row + 1,
    }
}

fn parse_legacy_sql_constraints(rhs: Node<'_>, src: &[u8]) -> Vec<ConstraintInfo> {
    let mut out = Vec::new();
    if rhs.kind() != "list" && rhs.kind() != "tuple" {
        return out;
    }
    let mut cursor = rhs.walk();
    for item in rhs.named_children(&mut cursor) {
        if item.kind() == "tuple" {
            if let Some(first) = item.named_child(0) {
                if let Some(name) = extract_string_literal(first, src) {
                    out.push(ConstraintInfo {
                        name,
                        kind: "_sql_constraints".to_string(),
                        line: item.start_position().row + 1,
                    });
                }
            }
        }
    }
    out
}

fn scan_module_acls(
    mod_name: &str,
    mod_path: &Path,
    model_name: &str,
    model_xml_suffix: &str,
) -> Vec<AclRow> {
    let mut rows = Vec::new();
    for rel in ["security/ir.access.csv", "security/ir.model.access.csv"] {
        let full = mod_path.join(rel);
        if !full.is_file() {
            continue;
        }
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
        // Odoo 16-19 uses model_id:id / model_id/id with model_<underscored>; Odoo 20 ir.access.csv uses model_id with dotted name
        let model_i = col_idx(&["model_id:id", "model_id/id", "model_id"]);
        let group_i = col_idx(&["group_id:id", "group_id/id", "group_id"]);
        let op_i = col_idx(&["operation"]);
        let domain_i = col_idx(&["domain"]);
        let r_i = col_idx(&["perm_read"]);
        let w_i = col_idx(&["perm_write"]);
        let c_i = col_idx(&["perm_create"]);
        let u_i = col_idx(&["perm_unlink"]);

        let (Some(id_i), Some(model_i)) = (id_i, model_i) else {
            continue;
        };

        for (line_idx, line) in lines {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let cols: Vec<&str> = parse_csv_line(trimmed);
            let Some(model_val) = cols.get(model_i).map(|s| s.trim()) else {
                continue;
            };
            let matches = model_val == model_name
                || model_val == model_xml_suffix
                || model_val.ends_with(&format!(".{model_xml_suffix}"));
            if !matches {
                continue;
            }
            let id = cols.get(id_i).map(|s| s.trim()).unwrap_or("").to_string();
            let group_id = group_i
                .and_then(|i| cols.get(i))
                .map(|s| s.trim())
                .unwrap_or("")
                .to_string();
            let permissions = if let Some(oi) = op_i {
                let op = cols
                    .get(oi)
                    .map(|s| s.trim().to_ascii_lowercase())
                    .unwrap_or_default();
                format!(
                    "{}{}{}{}",
                    if op.contains('r') { 'r' } else { '-' },
                    if op.contains('w') || op.contains('u') {
                        'w'
                    } else {
                        '-'
                    },
                    if op.contains('c') { 'c' } else { '-' },
                    if op.contains('d') { 'u' } else { '-' }
                )
            } else {
                let flag = |idx: Option<usize>, ch: char| -> char {
                    let on = idx
                        .and_then(|i| cols.get(i))
                        .map(|s| matches!(s.trim(), "1" | "true" | "True"))
                        .unwrap_or(false);
                    if on {
                        ch
                    } else {
                        '-'
                    }
                };
                format!(
                    "{}{}{}{}",
                    flag(r_i, 'r'),
                    flag(w_i, 'w'),
                    flag(c_i, 'c'),
                    flag(u_i, 'u')
                )
            };
            let domain = domain_i
                .and_then(|i| cols.get(i))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            rows.push(AclRow {
                module: mod_name.to_string(),
                is_local: false,
                path: String::new(),
                file: rel.to_string(),
                line: line_idx + 1,
                id,
                model_id: model_val.to_string(),
                group_id,
                permissions,
                domain,
            });
        }
    }
    rows
}

pub fn parse_csv_line(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_quotes = false;
    let bytes = line.as_bytes();
    for i in 0..bytes.len() {
        match bytes[i] {
            b'"' => in_quotes = !in_quotes,
            b',' if !in_quotes => {
                out.push(line[start..i].trim().trim_matches('"'));
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(line[start..].trim().trim_matches('"'));
    out
}

fn extract_string_literal(node: Node<'_>, src: &[u8]) -> Option<String> {
    if node.kind() != "string" && node.kind() != "concatenated_string" {
        return None;
    }
    let raw = node.utf8_text(src).ok()?;
    if node.kind() == "concatenated_string" {
        let mut out = String::new();
        let mut cursor = node.walk();
        for ch in node.named_children(&mut cursor) {
            if let Some(s) = extract_string_literal(ch, src) {
                out.push_str(&s);
            }
        }
        return Some(out);
    }
    let s = raw.trim_start_matches(['r', 'R', 'u', 'U', 'b', 'B', 'f', 'F']);
    for q in ["\"\"\"", "'''", "\"", "'"] {
        if s.len() >= q.len() * 2 && s.starts_with(q) && s.ends_with(q) {
            return Some(s[q.len()..s.len() - q.len()].to_string());
        }
    }
    None
}

fn extract_string_list_literal(node: Node<'_>, src: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    if node.kind() != "list" && node.kind() != "tuple" {
        return out;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(s) = extract_string_literal(child, src) {
            out.push(s);
        }
    }
    out
}

fn extract_bool_literal(node: Node<'_>) -> Option<bool> {
    match node.kind() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

pub fn render_model_text(r: &ModelReport) -> String {
    let mut lines = Vec::new();
    let scope_note = r
        .scope_module
        .as_deref()
        .map(|s| format!(" (scope: {s})"))
        .unwrap_or_default();
    let local_note = if r.only_local { " [only-local]" } else { "" };
    lines.push(format!(
        "Model: {}{scope_note}{local_note} | scanned {} modules | {} contribution(s){}",
        r.model,
        r.modules_scanned,
        r.contributions_count,
        if r.truncated { " [truncated]" } else { "" }
    ));

    for c in &r.contributions {
        let tag = if c.is_local { " [local]" } else { "" };
        let mut counts = Vec::new();
        if let Some(n) = c.fields_count {
            counts.push(format!("fields={n}"));
        }
        if let Some(n) = c.methods_count {
            counts.push(format!("methods={n}"));
        }
        if let Some(n) = c.constraints_count {
            counts.push(format!("constraints={n}"));
        }
        let counts_note = if counts.is_empty() {
            String::new()
        } else {
            format!(" ({})", counts.join(", "))
        };
        lines.push(format!(
            "\n[{}]{tag} {} ({}:{}) class {} [{}]{counts_note}",
            c.module,
            c.kind,
            c.path,
            c.line,
            c.class_name,
            c.base_classes.join(", ")
        ));
        if !c.fields.is_empty() {
            lines.push(format!("  Fields ({}):", c.fields.len()));
            for f in &c.fields {
                let mut extras = Vec::new();
                if let Some(ref cm) = f.comodel_name {
                    extras.push(format!("->{cm}"));
                }
                if let Some(ref comp) = f.compute {
                    extras.push(format!("compute={comp}"));
                }
                if let Some(ref rel) = f.related {
                    extras.push(format!("related={rel}"));
                }
                if let Some(true) = f.store {
                    extras.push("store=True".to_string());
                }
                if let Some(true) = f.check_company {
                    extras.push("check_company=True".to_string());
                }
                lines.push(format!(
                    "    - {}: {} {} (L{})",
                    f.name,
                    f.field_type,
                    extras.join(" "),
                    f.line
                ));
            }
        }
        if !c.constraints.is_empty() {
            lines.push(format!("  Constraints ({}):", c.constraints.len()));
            for k in &c.constraints {
                lines.push(format!("    - {} [{}] (L{})", k.name, k.kind, k.line));
            }
        }
        if !c.methods.is_empty() {
            lines.push(format!("  Methods ({}):", c.methods.len()));
            for m in &c.methods {
                let decs = if m.decorators.is_empty() {
                    String::new()
                } else {
                    format!(" {}", m.decorators.join(" "))
                };
                lines.push(format!("    - def {} (L{}){decs}", m.name, m.line));
            }
        }
    }

    if !r.acl_rows.is_empty() {
        lines.push(format!("\nACL rows ({}):", r.acl_rows.len()));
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
        }
    }
    lines.join("\n")
}
