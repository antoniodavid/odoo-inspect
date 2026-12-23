use serde::Serialize;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct WorkspaceOptions {
    pub root: PathBuf,
    pub config: Option<PathBuf>,
    pub addons_path: Vec<PathBuf>,
    pub odoo_src: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PathRemapping {
    pub from: String,
    pub to: PathBuf,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedWorkspace {
    pub root: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub odoo_src: Option<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub addons_paths: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_file: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub addons_yaml: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub odools_toml: Option<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remappings: Vec<PathRemapping>,
    pub source_kind: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

pub fn resolve_workspace(opts: &WorkspaceOptions) -> Result<ResolvedWorkspace, String> {
    let root = fs::canonicalize(&opts.root)
        .map_err(|e| format!("cannot resolve root '{}': {e}", opts.root.display()))?;

    let mut warnings = Vec::new();
    let mut remappings = Vec::new();
    let mut config_file = None;
    let mut addons_yaml = None;
    let mut odools_toml = None;
    let mut odools_odoo_src: Option<PathBuf> = None;
    let mut addons_paths = Vec::new();
    let doodba_root = find_doodba_root(&root);
    let source_kind: String;

    if !opts.addons_path.is_empty() {
        source_kind = "explicit_flags".to_string();
        for p in &opts.addons_path {
            if p.is_dir() {
                push_unique(&mut addons_paths, canonical_or_own(p));
            } else {
                warnings.push(format!(
                    "explicit addons path does not exist: {}",
                    p.display()
                ));
            }
        }
    } else if let Some(cfg) = opts.config.clone().or_else(|| find_odoo_conf(&root)) {
        if !cfg.is_file() {
            return Err(format!("config file does not exist: {}", cfg.display()));
        }
        let cfg_abs = canonical_or_own(&cfg);
        config_file = Some(cfg_abs.clone());
        let raw_paths = parse_odoo_conf_addons_path(&cfg_abs)?;
        if !raw_paths.is_empty() {
            for raw in raw_paths {
                let p = PathBuf::from(&raw);
                if p.is_dir() {
                    push_unique(&mut addons_paths, canonical_or_own(&p));
                } else if let Some(remapped) =
                    remap_doodba_container_path(&raw, doodba_root.as_deref())
                {
                    remappings.push(PathRemapping {
                        from: raw,
                        to: remapped.clone(),
                        reason: "doodba_container_remap".to_string(),
                    });
                    push_unique(&mut addons_paths, remapped);
                } else {
                    warnings.push(format!(
                        "addons_path entry from {} not found on host: {raw}",
                        cfg_abs.display()
                    ));
                }
            }
        }
        if !addons_paths.is_empty() {
            source_kind = "odoo_conf".to_string();
        } else {
            source_kind = fill_doodba_or_fallback(
                &root,
                doodba_root.as_deref(),
                &mut addons_paths,
                &mut addons_yaml,
                &mut warnings,
            );
        }
    } else if let Some(toml_path) = find_odools_toml(&root) {
        let abs_toml = canonical_or_own(&toml_path);
        odools_toml = Some(abs_toml.clone());
        match parse_odools_toml(&abs_toml) {
            Ok((op, paths)) => {
                for p in paths {
                    if p.is_dir() {
                        push_unique(&mut addons_paths, canonical_or_own(&p));
                    } else {
                        warnings.push(format!(
                            "addons_paths entry from {} not found: {}",
                            abs_toml.display(),
                            p.display()
                        ));
                    }
                }
                if let Some(odoo_p) = op {
                    if odoo_p.is_dir() {
                        let canon_odoo = canonical_or_own(&odoo_p);
                        for sub in ["addons", "odoo/addons"] {
                            let sd = canon_odoo.join(sub);
                            if sd.is_dir() {
                                push_unique(&mut addons_paths, canonical_or_own(&sd));
                            }
                        }
                        odools_odoo_src = Some(canon_odoo);
                    }
                }
                if !addons_paths.is_empty() {
                    source_kind = "odools_toml".to_string();
                } else {
                    source_kind = fill_doodba_or_fallback(
                        &root,
                        doodba_root.as_deref(),
                        &mut addons_paths,
                        &mut addons_yaml,
                        &mut warnings,
                    );
                }
            }
            Err(e) => {
                warnings.push(format!("failed to parse {}: {e}", abs_toml.display()));
                source_kind = fill_doodba_or_fallback(
                    &root,
                    doodba_root.as_deref(),
                    &mut addons_paths,
                    &mut addons_yaml,
                    &mut warnings,
                );
            }
        }
    } else {
        source_kind = fill_doodba_or_fallback(
            &root,
            doodba_root.as_deref(),
            &mut addons_paths,
            &mut addons_yaml,
            &mut warnings,
        );
    }

    if addons_yaml.is_none() {
        if let Some(ref dr) = doodba_root {
            let candidate = dr.join("odoo/custom/src/addons.yaml");
            if candidate.is_file() {
                addons_yaml = Some(candidate);
            }
        }
    }

    let odoo_src = odools_odoo_src
        .or_else(|| resolve_odoo_src(&opts.odoo_src, doodba_root.as_deref(), &addons_paths, &root));
    if let Some(ref src) = odoo_src {
        let base_addons = src.join("odoo/addons");
        if base_addons.is_dir() {
            push_unique(&mut addons_paths, canonical_or_own(&base_addons));
        }
    } else {
        warnings.push("Odoo core source (odoo/release.py) not located".to_string());
    }

    Ok(ResolvedWorkspace {
        root,
        odoo_src,
        addons_paths,
        config_file,
        addons_yaml,
        odools_toml,
        remappings,
        source_kind,
        warnings,
    })
}

fn fill_doodba_or_fallback(
    root: &Path,
    doodba_root: Option<&Path>,
    addons_paths: &mut Vec<PathBuf>,
    addons_yaml: &mut Option<PathBuf>,
    warnings: &mut Vec<String>,
) -> String {
    if let Some(dr) = doodba_root {
        let auto_addons = dr.join("odoo/auto/addons");
        if auto_addons.is_dir() {
            push_unique(addons_paths, canonical_or_own(&auto_addons));
            return "doodba_auto_addons".to_string();
        }

        let yaml_path = dr.join("odoo/custom/src/addons.yaml");
        if yaml_path.is_file() {
            *addons_yaml = Some(yaml_path.clone());
            match parse_addons_yaml_repos(&yaml_path) {
                Ok(repos) => {
                    let src_root = dr.join("odoo/custom/src");
                    for repo in repos {
                        let repo_dir = src_root.join(&repo);
                        if repo_dir.is_dir() {
                            push_unique(addons_paths, canonical_or_own(&repo_dir));
                        } else {
                            warnings.push(format!(
                                "active repo '{repo}' from addons.yaml not found at {}",
                                repo_dir.display()
                            ));
                        }
                    }
                    for core_sub in ["odoo/addons", "odoo/odoo/addons"] {
                        let core_dir = src_root.join(core_sub);
                        if core_dir.is_dir() {
                            push_unique(addons_paths, canonical_or_own(&core_dir));
                        }
                    }
                    if !addons_paths.is_empty() {
                        return "doodba_addons_yaml".to_string();
                    }
                }
                Err(e) => warnings.push(format!("failed to parse {}: {e}", yaml_path.display())),
            }
        }
    }

    push_unique(addons_paths, root.to_path_buf());
    if let Ok(entries) = fs::read_dir(root) {
        let mut subdirs = Vec::new();
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir()
                && !p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .starts_with('.')
                && has_child_manifest(&p)
                && !p.join("__manifest__.py").is_file()
            {
                subdirs.push(canonical_or_own(&p));
            }
        }
        subdirs.sort();
        for sub in subdirs {
            push_unique(addons_paths, sub);
        }
    }
    "fallback_local".to_string()
}

fn has_child_manifest(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries
        .flatten()
        .any(|e| e.path().is_dir() && e.path().join("__manifest__.py").is_file())
}

fn find_doodba_root(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start);
    for _ in 0..8 {
        let dir = cur?;
        let has_auto =
            dir.join("odoo/auto/odoo.conf").is_file() || dir.join("odoo/auto/addons").is_dir();
        let has_yaml = dir.join("odoo/custom/src/addons.yaml").is_file();
        if has_auto || has_yaml {
            return Some(dir.to_path_buf());
        }
        cur = dir.parent();
    }
    None
}

fn find_odoo_conf(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start);
    for _ in 0..6 {
        let dir = cur?;
        for rel in ["odoo.conf", "odoo/auto/odoo.conf", "config/odoo.conf"] {
            let candidate = dir.join(rel);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        cur = dir.parent();
    }
    None
}

fn find_odools_toml(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start);
    for _ in 0..4 {
        let dir = cur?;
        let candidate = dir.join("odools.toml");
        if candidate.is_file() {
            return Some(candidate);
        }
        cur = dir.parent();
    }
    None
}

fn unquote_toml_string(raw: &str) -> Option<String> {
    let s = raw.split('#').next()?.trim();
    if let Some(v) = s.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        let mut out = String::with_capacity(v.len());
        let mut chars = v.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('\\') => out.push('\\'),
                    Some('"') => out.push('"'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        return Some(out);
    }
    if let Some(v) = s.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')) {
        return Some(v.to_string());
    }
    None
}

fn strip_windows_verbatim_prefix(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.to_string()
    }
}

fn escape_toml_basic_string(s: &str) -> String {
    s.replace('\\', r"\\").replace('"', "\\\"")
}

fn format_toml_path(p: &Path) -> String {
    escape_toml_basic_string(&strip_windows_verbatim_prefix(&p.to_string_lossy()))
}

fn resolve_relative(base: &Path, raw: &str) -> PathBuf {
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        p
    } else {
        base.join(p)
    }
}

pub fn parse_odools_toml(path: &Path) -> Result<(Option<PathBuf>, Vec<PathBuf>), String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut odoo_path = None;
    let mut addons_paths = Vec::new();
    let mut in_addons_array = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if in_addons_array {
            let without_comment = trimmed.split('#').next().unwrap_or("").trim();
            if let Some(before_close) = without_comment.strip_suffix(']') {
                for item in before_close.split(',') {
                    if let Some(s) = unquote_toml_string(item) {
                        addons_paths.push(resolve_relative(base_dir, &s));
                    }
                }
                in_addons_array = false;
            } else {
                for item in without_comment.split(',') {
                    if let Some(s) = unquote_toml_string(item) {
                        addons_paths.push(resolve_relative(base_dir, &s));
                    }
                }
            }
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "odoo_path" if odoo_path.is_none() => {
                    if let Some(s) = unquote_toml_string(val) {
                        odoo_path = Some(resolve_relative(base_dir, &s));
                    }
                }
                "addons_paths" if addons_paths.is_empty() => {
                    let without_comment = val.split('#').next().unwrap_or("").trim();
                    if let Some(after_open) = without_comment.strip_prefix('[') {
                        if let Some(inside) = after_open.strip_suffix(']') {
                            for item in inside.split(',') {
                                if let Some(s) = unquote_toml_string(item) {
                                    addons_paths.push(resolve_relative(base_dir, &s));
                                }
                            }
                        } else {
                            for item in after_open.split(',') {
                                if let Some(s) = unquote_toml_string(item) {
                                    addons_paths.push(resolve_relative(base_dir, &s));
                                }
                            }
                            in_addons_array = true;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    Ok((odoo_path, addons_paths))
}

pub fn render_odools_toml(ws: &ResolvedWorkspace) -> String {
    let mut lines = Vec::new();
    lines.push("[[config]]".to_string());
    lines.push("name = \"default\"".to_string());
    if let Some(ref src) = ws.odoo_src {
        lines.push(format!("odoo_path = \"{}\"", format_toml_path(src)));
    }
    lines.push("addons_paths = [".to_string());
    for p in &ws.addons_paths {
        lines.push(format!("    \"{}\",", format_toml_path(p)));
    }
    lines.push("]".to_string());
    lines.join("\n")
}

pub fn parse_odoo_conf_addons_path(conf_path: &Path) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(conf_path)
        .map_err(|e| format!("failed to read {}: {e}", conf_path.display()))?;
    let mut in_options = false;
    let mut paths = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_options = trimmed[1..trimmed.len() - 1]
                .trim()
                .eq_ignore_ascii_case("options");
            continue;
        }
        if !in_options {
            continue;
        }
        if let Some((key, val)) = trimmed.split_once('=') {
            if key.trim().eq_ignore_ascii_case("addons_path") {
                for item in val.split(',') {
                    let p = item.trim();
                    if !p.is_empty() {
                        paths.push(p.to_string());
                    }
                }
            }
        }
    }
    Ok(paths)
}

fn remap_doodba_container_path(raw: &str, doodba_root: Option<&Path>) -> Option<PathBuf> {
    let dr = doodba_root?;
    let rest = raw.strip_prefix("/opt/odoo/")?;
    let candidate = dr.join("odoo").join(rest);
    if candidate.is_dir() {
        Some(canonical_or_own(&candidate))
    } else {
        None
    }
}

pub fn parse_addons_yaml_repos(yaml_path: &Path) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(yaml_path)
        .map_err(|e| format!("failed to read {}: {e}", yaml_path.display()))?;
    let mut repos = BTreeSet::new();
    for line in text.lines() {
        if line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((key, _)) = trimmed.split_once(':') {
            let repo = key.trim().trim_matches('"').trim_matches('\'');
            if !repo.is_empty() {
                repos.insert(repo.to_string());
            }
        }
    }
    Ok(repos.into_iter().collect())
}

fn resolve_odoo_src(
    explicit: &Option<PathBuf>,
    doodba_root: Option<&Path>,
    addons_paths: &[PathBuf],
    root: &Path,
) -> Option<PathBuf> {
    if let Some(p) = explicit {
        if p.join("odoo/release.py").is_file() {
            return Some(canonical_or_own(p));
        }
        if p.join("release.py").is_file() {
            return p.parent().map(canonical_or_own);
        }
    }

    if let Some(dr) = doodba_root {
        let core = dr.join("odoo/custom/src/odoo");
        if core.join("odoo/release.py").is_file() {
            return Some(canonical_or_own(&core));
        }
    }

    for ap in addons_paths {
        // Resolve symlink inside auto/addons if needed
        if let Ok(entries) = fs::read_dir(ap) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name == "base" || name == "web" {
                    if let Ok(target) = fs::canonicalize(entry.path()) {
                        let mut cur = target.parent();
                        for _ in 0..4 {
                            if let Some(dir) = cur {
                                if dir.join("odoo/release.py").is_file() {
                                    return Some(canonical_or_own(dir));
                                }
                                cur = dir.parent();
                            }
                        }
                    }
                }
            }
        }
        let mut cur = Some(ap.as_path());
        for _ in 0..4 {
            if let Some(dir) = cur {
                if dir.join("odoo/release.py").is_file() {
                    return Some(canonical_or_own(dir));
                }
                cur = dir.parent();
            }
        }
    }

    let mut cur = Some(root);
    for _ in 0..4 {
        if let Some(dir) = cur {
            if dir.join("odoo/release.py").is_file() {
                return Some(canonical_or_own(dir));
            }
            cur = dir.parent();
        }
    }

    None
}

fn push_unique(vec: &mut Vec<PathBuf>, item: PathBuf) {
    if !vec.contains(&item) {
        vec.push(item);
    }
}

fn canonical_or_own(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_windows_verbatim_prefix_handles_drive_unc_and_unix() {
        assert_eq!(
            strip_windows_verbatim_prefix(r"\\?\C:\foo\bar"),
            r"C:\foo\bar"
        );
        assert_eq!(
            strip_windows_verbatim_prefix(r"\\?\UNC\srv\share\dir"),
            r"\\srv\share\dir"
        );
        assert_eq!(strip_windows_verbatim_prefix("/unix/path"), "/unix/path");
    }

    #[test]
    fn escape_and_unquote_toml_basic_string_round_trip() {
        let raw = r#"C:\Users\demo\"addons"\odoo"#;
        let escaped = escape_toml_basic_string(raw);
        assert_eq!(escaped, r#"C:\\Users\\demo\\\"addons\"\\odoo"#);
        let quoted = format!("\"{escaped}\"");
        assert_eq!(unquote_toml_string(&quoted).as_deref(), Some(raw));
        // Unknown escape sequences remain intact for hand-written Windows paths
        assert_eq!(
            unquote_toml_string(r#""C:\new\test""#).as_deref(),
            Some(r"C:\new\test")
        );
        // Literal strings remain verbatim
        assert_eq!(
            unquote_toml_string(r"'C:\Users\demo\odoo'").as_deref(),
            Some(r"C:\Users\demo\odoo")
        );
    }
}
