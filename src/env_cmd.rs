use crate::manifest::parse_manifest;
use crate::workspace::{PathRemapping, ResolvedWorkspace};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
pub struct Discrepancy {
    pub kind: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalAddonInfo {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnvReport {
    pub root: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub odoo_src: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_series: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_version_info: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_branch: Option<String>,
    pub edition: String,
    pub enterprise_present_inactive: bool,
    pub source_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_file: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub addons_yaml: Option<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub addons_paths: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remappings: Vec<PathRemapping>,
    pub local_addons_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub local_manifest_series: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub local_addons_sample: Vec<LocalAddonInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub discrepancies: Vec<Discrepancy>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

pub fn build_env_report(ws: &ResolvedWorkspace) -> EnvReport {
    let (release_series, release_version_info) = ws
        .odoo_src
        .as_deref()
        .and_then(|src| parse_release_py(&src.join("odoo/release.py")))
        .map(|(s, v)| (Some(s), Some(v)))
        .unwrap_or((None, None));

    let git_branch = detect_git_branch(&ws.root);
    let (edition, enterprise_present_inactive) = detect_edition(ws);
    let local_addons = scan_local_addons(&ws.root);

    let mut series_counts: BTreeMap<String, usize> = BTreeMap::new();
    for addon in &local_addons {
        if let Some(ref s) = addon.series {
            *series_counts.entry(s.clone()).or_default() += 1;
        }
    }
    let local_manifest_series: Vec<String> = series_counts.keys().cloned().collect();

    let mut discrepancies = Vec::new();
    if let Some(ref rel) = release_series {
        for ms in &local_manifest_series {
            if ms != rel {
                let count = series_counts.get(ms).copied().unwrap_or(0);
                let mut offenders: Vec<String> = local_addons
                    .iter()
                    .filter(|a| a.series.as_deref() == Some(ms.as_str()))
                    .map(|a| match a.version.as_deref() {
                        Some(v) => format!("{} ({v})", a.name),
                        None => a.name.clone(),
                    })
                    .collect();
                if offenders.len() > 10 {
                    offenders.truncate(10);
                    offenders.push("...".to_string());
                }
                discrepancies.push(Discrepancy {
                    kind: "release_vs_manifest".to_string(),
                    message: format!(
                        "release.py reports {rel} but {count} local addon manifest(s) declare {ms}: {}",
                        offenders.join(", ")
                    ),
                });
            }
        }
        if let Some(ref br) = git_branch {
            if let Some(branch_series) = looks_like_odoo_series(br) {
                if &branch_series != rel {
                    discrepancies.push(Discrepancy {
                        kind: "release_vs_branch".to_string(),
                        message: format!(
                            "release.py reports {rel} but current git branch is '{br}'"
                        ),
                    });
                }
            }
        }
    }

    EnvReport {
        root: ws.root.clone(),
        odoo_src: ws.odoo_src.clone(),
        release_series,
        release_version_info,
        git_branch,
        edition,
        enterprise_present_inactive,
        source_kind: ws.source_kind.clone(),
        config_file: ws.config_file.clone(),
        addons_yaml: ws.addons_yaml.clone(),
        addons_paths: ws.addons_paths.clone(),
        remappings: ws.remappings.clone(),
        local_addons_count: local_addons.len(),
        local_manifest_series,
        local_addons_sample: local_addons.into_iter().take(50).collect(),
        discrepancies,
        warnings: ws.warnings.clone(),
    }
}

pub fn render_env_text(report: &EnvReport) -> String {
    let mut lines = Vec::new();
    lines.push(format!("Root: {}", report.root.display()));
    lines.push(format!(
        "Odoo release: {}",
        report.release_series.as_deref().unwrap_or("unknown")
    ));
    if let Some(ref src) = report.odoo_src {
        lines.push(format!("Odoo source: {}", src.display()));
    }
    lines.push(format!(
        "Git branch: {}",
        report.git_branch.as_deref().unwrap_or("none")
    ));
    let inactive_note = if report.enterprise_present_inactive {
        " (enterprise dir present but inactive)"
    } else {
        ""
    };
    lines.push(format!("Edition: {}{inactive_note}", report.edition));
    lines.push(format!("Resolution source: {}", report.source_kind));
    if let Some(ref cfg) = report.config_file {
        lines.push(format!("Config file: {}", cfg.display()));
    }
    if let Some(ref yaml) = report.addons_yaml {
        lines.push(format!("Addons YAML: {}", yaml.display()));
    }
    lines.push(format!("Addons paths ({}):", report.addons_paths.len()));
    for p in &report.addons_paths {
        lines.push(format!("  - {}", p.display()));
    }
    if !report.remappings.is_empty() {
        lines.push("Remappings:".to_string());
        for r in &report.remappings {
            lines.push(format!(
                "  - {} -> {} ({})",
                r.from,
                r.to.display(),
                r.reason
            ));
        }
    }
    lines.push(format!(
        "Local addons: {} (series: {})",
        report.local_addons_count,
        if report.local_manifest_series.is_empty() {
            "none".to_string()
        } else {
            report.local_manifest_series.join(", ")
        }
    ));
    if !report.discrepancies.is_empty() {
        lines.push("Discrepancies:".to_string());
        for d in &report.discrepancies {
            lines.push(format!("  - [{}] {}", d.kind, d.message));
        }
    }
    if !report.warnings.is_empty() {
        lines.push("Warnings:".to_string());
        for w in &report.warnings {
            lines.push(format!("  - {w}"));
        }
    }
    lines.join("\n")
}

pub fn parse_release_py(path: &Path) -> Option<(String, String)> {
    let text = fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("version_info") {
            let Some((_, val)) = rest.split_once('=') else {
                continue;
            };
            let tuple_text = val.trim();
            let inside = tuple_text.strip_prefix('(')?.split(')').next()?;
            let parts: Vec<&str> = inside.split(',').map(|s| s.trim()).collect();
            if parts.len() >= 2 {
                let major = parts[0].parse::<u32>().ok()?;
                let minor = parts[1].parse::<u32>().ok()?;
                return Some((format!("{major}.{minor}"), format!("({inside})")));
            }
        }
    }
    None
}

fn detect_git_branch(root: &Path) -> Option<String> {
    let out = Command::new("git")
        .args(["-C", root.to_str()?, "rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn detect_edition(ws: &ResolvedWorkspace) -> (String, bool) {
    let mut enterprise_active = false;
    let mut checked_roots = BTreeSet::new();
    for ap in &ws.addons_paths {
        let s = ap.to_string_lossy();
        if s.contains("/enterprise") || s.ends_with("enterprise") {
            enterprise_active = true;
        }
        if let Ok(entries) = fs::read_dir(ap) {
            for entry in entries.flatten() {
                if let Ok(target) = fs::canonicalize(entry.path()) {
                    let ts = target.to_string_lossy();
                    if ts.contains("/enterprise/") {
                        enterprise_active = true;
                        break;
                    }
                }
            }
        }
        if let Some(parent) = ap.parent() {
            checked_roots.insert(parent.to_path_buf());
        }
    }
    if let Some(ref src) = ws.odoo_src {
        if let Some(parent) = src.parent() {
            checked_roots.insert(parent.to_path_buf());
        }
    }
    if let Some(ref yaml) = ws.addons_yaml {
        if let Some(parent) = yaml.parent() {
            checked_roots.insert(parent.to_path_buf());
        }
    }

    let mut enterprise_inactive = false;
    if !enterprise_active {
        for dir in checked_roots {
            let ent = dir.join("enterprise");
            if ent.is_dir()
                && ent
                    .read_dir()
                    .map(|mut d| d.next().is_some())
                    .unwrap_or(false)
            {
                enterprise_inactive = true;
                break;
            }
        }
    }

    if enterprise_active {
        ("enterprise".to_string(), false)
    } else {
        ("community".to_string(), enterprise_inactive)
    }
}

fn scan_local_addons(root: &Path) -> Vec<LocalAddonInfo> {
    let mut addons = Vec::new();
    if root.join("__manifest__.py").is_file() {
        let name = root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("addon")
            .to_string();
        let version = parse_manifest(&root.join("__manifest__.py"))
            .ok()
            .and_then(|m| m.version);
        let series = version.as_deref().and_then(extract_series);
        addons.push(LocalAddonInfo {
            name,
            version,
            series,
        });
        return addons;
    }

    let Ok(entries) = fs::read_dir(root) else {
        return addons;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let manifest = p.join("__manifest__.py");
        if !manifest.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()).map(String::from) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let version = parse_manifest(&manifest).ok().and_then(|m| m.version);
        let series = version.as_deref().and_then(extract_series);
        addons.push(LocalAddonInfo {
            name,
            version,
            series,
        });
    }
    addons.sort_by(|a, b| a.name.cmp(&b.name));
    addons
}

pub fn extract_series(version: &str) -> Option<String> {
    let mut parts = version.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    Some(format!("{major}.{minor}"))
}

fn looks_like_odoo_series(branch: &str) -> Option<String> {
    let cleaned = branch.trim();
    let mut parts = cleaned.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    if (10..=30).contains(&major) {
        Some(format!("{major}.{minor}"))
    } else {
        None
    }
}
