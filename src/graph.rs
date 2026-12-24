use crate::manifest::{parse_manifest, AutoInstall, Manifest};
use crate::manifest_cache::{
    load_manifest_cache, resolve_cache_path, save_manifest_cache, CachedManifest, FileStamp,
};
use crate::workspace::ResolvedWorkspace;
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct ModuleInfo {
    pub name: String,
    pub path: PathBuf,
    pub is_local: bool,
    pub manifest: Manifest,
}

#[derive(Debug, Clone)]
pub struct ModuleGraph {
    pub root: PathBuf,
    pub modules: BTreeMap<String, ModuleInfo>,
    pub non_installable_modules: Vec<String>,
    pub load_order: Vec<String>,
    pub order_index: BTreeMap<String, usize>,
    pub parse_errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModuleEntry {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub path: PathBuf,
    pub is_local: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DepsReport {
    pub module: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub path: PathBuf,
    pub total_active_modules: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub direct_depends: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub transitive_depends: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing_depends: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub auto_install_bridges: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reverse_depends_direct: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reverse_depends_transitive: Vec<String>,
    pub search_universe_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub search_universe: Vec<ModuleEntry>,
}

impl ModuleGraph {
    pub fn build(ws: &ResolvedWorkspace) -> Self {
        let mut discovered: Vec<(String, PathBuf)> = Vec::new();
        let mut seen = BTreeSet::new();

        for ap in &ws.addons_paths {
            let Ok(entries) = fs::read_dir(ap) else {
                continue;
            };
            let mut local = Vec::new();
            for entry in entries.flatten() {
                let p = entry.path();
                let Some(name) = entry.file_name().to_str().map(String::from) else {
                    continue;
                };
                if name.starts_with('.') || name == "__pycache__" {
                    continue;
                }
                let manifest_path = p.join("__manifest__.py");
                if manifest_path.is_file() {
                    let resolved = fs::canonicalize(&p).unwrap_or(p);
                    local.push((name, resolved));
                }
            }
            local.sort_by(|a, b| a.0.cmp(&b.0));
            for (name, path) in local {
                if seen.insert(name.clone()) {
                    discovered.push((name, path));
                }
            }
        }

        let cache_path = resolve_cache_path();
        let mut cache = cache_path
            .as_deref()
            .map(load_manifest_cache)
            .unwrap_or_default();
        let mut parsed: Vec<(String, PathBuf, Result<Manifest, String>)> =
            Vec::with_capacity(discovered.len());
        let mut misses: Vec<(String, PathBuf, Option<FileStamp>)> = Vec::new();

        for (name, path) in discovered {
            let manifest_path = path.join("__manifest__.py");
            let stamp = if cache_path.is_some() {
                FileStamp::from_path(&manifest_path)
            } else {
                None
            };
            if let Some(st) = stamp {
                let key = manifest_path.to_string_lossy();
                if let Some(cached) = cache.get(key.as_ref()) {
                    if st.matches(cached) {
                        parsed.push((name, path, Ok(cached.manifest.clone())));
                        continue;
                    }
                }
            }
            misses.push((name, path, stamp));
        }

        type ParsedMiss = (String, PathBuf, Option<FileStamp>, Result<Manifest, String>);
        let miss_parsed: Vec<ParsedMiss> = misses
            .into_par_iter()
            .map(|(name, path, stamp)| {
                let res = parse_manifest(&path.join("__manifest__.py"));
                (name, path, stamp, res)
            })
            .collect();

        let mut cache_dirty = false;
        for (name, path, stamp, res) in miss_parsed {
            if let (Some(st), Ok(ref manifest)) = (stamp, &res) {
                let key = path.join("__manifest__.py").to_string_lossy().into_owned();
                cache.insert(
                    key,
                    CachedManifest {
                        mtime_secs: st.mtime_secs,
                        mtime_nanos: st.mtime_nanos,
                        len: st.len,
                        manifest: manifest.clone(),
                    },
                );
                cache_dirty = true;
            }
            parsed.push((name, path, res));
        }
        if cache_dirty {
            if let Some(cp) = cache_path.as_deref() {
                save_manifest_cache(cp, &cache);
            }
        }

        let mut modules = BTreeMap::new();
        let mut non_installable_modules = Vec::new();
        let mut parse_errors = Vec::new();
        for (name, path, res) in parsed {
            match res {
                Ok(manifest) => {
                    if !manifest.installable {
                        non_installable_modules.push(name);
                        continue;
                    }
                    let is_local = path.starts_with(&ws.root);
                    modules.insert(
                        name.clone(),
                        ModuleInfo {
                            name,
                            path,
                            is_local,
                            manifest,
                        },
                    );
                }
                Err(e) => parse_errors.push(format!("{name}: {e}")),
            }
        }
        non_installable_modules.sort();

        let load_order = topological_sort(&modules, modules.keys().cloned().collect());
        let order_index = load_order
            .iter()
            .enumerate()
            .map(|(i, n)| (n.clone(), i))
            .collect();

        ModuleGraph {
            root: ws.root.clone(),
            modules,
            non_installable_modules,
            load_order,
            order_index,
            parse_errors,
        }
    }

    pub fn has_local_modules(&self) -> bool {
        self.modules.values().any(|m| m.is_local)
    }

    pub fn is_local_module(&self, module: &str) -> bool {
        self.modules.get(module).is_some_and(|m| m.is_local)
    }

    pub fn resolve_file_path(&self, module: &str, rel_file: &str) -> String {
        let Some(info) = self.modules.get(module) else {
            return rel_file.replace('\\', "/");
        };
        let joined = info.path.join(rel_file);
        fs::canonicalize(&joined)
            .unwrap_or(joined)
            .to_string_lossy()
            .replace('\\', "/")
    }

    pub fn sort_by_load_order(&self, names: impl IntoIterator<Item = String>) -> Vec<String> {
        let mut items: Vec<String> = names.into_iter().collect();
        items.sort_by_key(|n| {
            (
                self.order_index.get(n).copied().unwrap_or(usize::MAX),
                n.clone(),
            )
        });
        items.dedup();
        items
    }

    pub fn deps_report(&self, module_name: &str) -> Result<DepsReport, String> {
        let info = self
            .modules
            .get(module_name)
            .ok_or_else(|| format!("module '{module_name}' not found in resolved addons_path"))?;

        let direct_depends = info.manifest.depends.clone();
        let mut visited = BTreeSet::new();
        let mut missing = BTreeSet::new();
        let mut stack = vec![module_name.to_string()];

        while let Some(cur) = stack.pop() {
            if !visited.insert(cur.clone()) {
                continue;
            }
            if let Some(m) = self.modules.get(&cur) {
                for dep in &m.manifest.depends {
                    if self.modules.contains_key(dep) {
                        if !visited.contains(dep) {
                            stack.push(dep.clone());
                        }
                    } else {
                        missing.insert(dep.clone());
                    }
                }
                if cur != "base" && self.modules.contains_key("base") && !visited.contains("base") {
                    stack.push("base".to_string());
                }
            }
        }

        // Fixed-point auto_install bridge expansion over the dependency closure
        let mut closure_with_bridges = visited.clone();
        let mut bridges = BTreeSet::new();
        loop {
            let mut added = false;
            for (cand_name, cand) in &self.modules {
                if closure_with_bridges.contains(cand_name) || !cand.manifest.installable {
                    continue;
                }
                let triggers = match &cand.manifest.auto_install {
                    AutoInstall::Bool(true) => {
                        !cand.manifest.depends.is_empty()
                            && cand
                                .manifest
                                .depends
                                .iter()
                                .all(|d| closure_with_bridges.contains(d))
                    }
                    AutoInstall::Modules(mods) => {
                        !mods.is_empty() && mods.iter().all(|d| closure_with_bridges.contains(d))
                    }
                    AutoInstall::Bool(false) => false,
                };
                if triggers {
                    bridges.insert(cand_name.clone());
                    closure_with_bridges.insert(cand_name.clone());
                    added = true;
                }
            }
            if !added {
                break;
            }
        }

        // Reverse dependencies graph
        let mut rev_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (name, m) in &self.modules {
            for dep in &m.manifest.depends {
                rev_map.entry(dep.clone()).or_default().push(name.clone());
            }
        }
        let mut reverse_direct = rev_map.get(module_name).cloned().unwrap_or_default();
        reverse_direct.sort();
        reverse_direct.dedup();

        let mut rev_visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        queue.push_back(module_name.to_string());
        while let Some(cur) = queue.pop_front() {
            if let Some(children) = rev_map.get(&cur) {
                for ch in children {
                    if rev_visited.insert(ch.clone()) {
                        queue.push_back(ch.clone());
                    }
                }
            }
        }
        rev_visited.remove(module_name);

        let mut universe_set = closure_with_bridges.clone();
        universe_set.extend(rev_visited.iter().cloned());
        let ordered_universe = self.sort_by_load_order(universe_set);

        let search_universe: Vec<ModuleEntry> = ordered_universe
            .iter()
            .filter_map(|n| {
                self.modules.get(n).map(|m| ModuleEntry {
                    name: m.name.clone(),
                    version: m.manifest.version.clone(),
                    path: m.path.clone(),
                    is_local: m.is_local,
                })
            })
            .collect();

        let transitive_depends = self.sort_by_load_order(
            visited
                .into_iter()
                .filter(|n| n != module_name)
                .collect::<Vec<_>>(),
        );
        let auto_install_bridges = self.sort_by_load_order(bridges);
        let reverse_depends_transitive = self.sort_by_load_order(rev_visited);

        Ok(DepsReport {
            module: module_name.to_string(),
            version: info.manifest.version.clone(),
            path: info.path.clone(),
            total_active_modules: self.modules.len(),
            direct_depends,
            transitive_depends,
            missing_depends: missing.into_iter().collect(),
            auto_install_bridges,
            reverse_depends_direct: reverse_direct,
            reverse_depends_transitive,
            search_universe_count: search_universe.len(),
            search_universe,
        })
    }

    pub fn transitive_depends_set(&self, module_name: &str) -> BTreeSet<String> {
        let mut visited = BTreeSet::new();
        let mut stack = vec![module_name.to_string()];
        while let Some(cur) = stack.pop() {
            if !visited.insert(cur.clone()) {
                continue;
            }
            if let Some(m) = self.modules.get(&cur) {
                for dep in &m.manifest.depends {
                    if self.modules.contains_key(dep) && !visited.contains(dep) {
                        stack.push(dep.clone());
                    }
                }
                if cur != "base" && self.modules.contains_key("base") && !visited.contains("base") {
                    stack.push("base".to_string());
                }
            }
        }
        visited
    }
}

fn topological_sort(
    modules: &BTreeMap<String, ModuleInfo>,
    subset: BTreeSet<String>,
) -> Vec<String> {
    let mut in_degree: BTreeMap<String, usize> = BTreeMap::new();
    let mut dependents: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for name in &subset {
        in_degree.entry(name.clone()).or_insert(0);
    }

    for name in &subset {
        if let Some(info) = modules.get(name) {
            let mut deps: BTreeSet<String> = info
                .manifest
                .depends
                .iter()
                .filter(|d| subset.contains(*d) && *d != name)
                .cloned()
                .collect();
            if name != "base" && subset.contains("base") {
                deps.insert("base".to_string());
            }
            for dep in deps {
                dependents.entry(dep).or_default().push(name.clone());
                *in_degree.entry(name.clone()).or_insert(0) += 1;
            }
        }
    }

    let mut ready: BTreeSet<String> = in_degree
        .iter()
        .filter(|(_, deg)| **deg == 0)
        .map(|(n, _)| n.clone())
        .collect();

    let mut order = Vec::with_capacity(subset.len());
    while let Some(cur) = ready.pop_first() {
        order.push(cur.clone());
        if let Some(children) = dependents.get(&cur) {
            for ch in children {
                if let Some(deg) = in_degree.get_mut(ch) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        ready.insert(ch.clone());
                    }
                }
            }
        }
    }

    // Cycle-safe deterministic fallback
    if order.len() < subset.len() {
        let seen: BTreeSet<String> = order.iter().cloned().collect();
        for name in subset {
            if !seen.contains(&name) {
                order.push(name);
            }
        }
    }

    order
}

pub fn render_deps_text(r: &DepsReport) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "Module: {} ({})",
        r.module,
        r.version.as_deref().unwrap_or("unknown")
    ));
    lines.push(format!("Path: {}", r.path.display()));
    lines.push(format!(
        "Search universe: {} / {} active modules",
        r.search_universe_count, r.total_active_modules
    ));
    lines.push(format!(
        "Direct depends ({}): {}",
        r.direct_depends.len(),
        if r.direct_depends.is_empty() {
            "none".to_string()
        } else {
            r.direct_depends.join(", ")
        }
    ));
    lines.push(format!(
        "Transitive depends ({}): {}",
        r.transitive_depends.len(),
        if r.transitive_depends.is_empty() {
            "none".to_string()
        } else {
            r.transitive_depends.join(", ")
        }
    ));
    if !r.auto_install_bridges.is_empty() {
        lines.push(format!(
            "Auto-install bridges ({}): {}",
            r.auto_install_bridges.len(),
            r.auto_install_bridges.join(", ")
        ));
    }
    if !r.missing_depends.is_empty() {
        lines.push(format!(
            "Missing depends ({}): {}",
            r.missing_depends.len(),
            r.missing_depends.join(", ")
        ));
    }
    lines.push(format!(
        "Reverse depends direct ({}): {}",
        r.reverse_depends_direct.len(),
        if r.reverse_depends_direct.is_empty() {
            "none".to_string()
        } else {
            r.reverse_depends_direct.join(", ")
        }
    ));
    if r.reverse_depends_transitive.len() > r.reverse_depends_direct.len() {
        lines.push(format!(
            "Reverse depends transitive ({}): {}",
            r.reverse_depends_transitive.len(),
            r.reverse_depends_transitive.join(", ")
        ));
    }
    lines.join("\n")
}
