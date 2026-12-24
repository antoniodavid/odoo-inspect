use crate::manifest::Manifest;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const CACHE_FILE_NAME: &str = "manifests-v1.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedManifest {
    pub mtime_secs: u64,
    pub mtime_nanos: u32,
    pub len: u64,
    pub manifest: Manifest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub mtime_secs: u64,
    pub mtime_nanos: u32,
    pub len: u64,
}

impl FileStamp {
    pub fn from_path(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        let modified = meta.modified().ok()?;
        let dur = modified.duration_since(UNIX_EPOCH).ok()?;
        Some(Self {
            mtime_secs: dur.as_secs(),
            mtime_nanos: dur.subsec_nanos(),
            len: meta.len(),
        })
    }

    pub fn matches(&self, cached: &CachedManifest) -> bool {
        self.len == cached.len
            && self.mtime_secs == cached.mtime_secs
            && self.mtime_nanos == cached.mtime_nanos
    }
}

pub fn resolve_cache_path() -> Option<PathBuf> {
    if let Ok(val) = env::var("ODOO_INSPECT_CACHE_DIR") {
        let trimmed = val.trim();
        let lower = trimmed.to_ascii_lowercase();
        if trimmed.is_empty() || matches!(lower.as_str(), "off" | "0" | "false" | "none") {
            return None;
        }
        return Some(PathBuf::from(trimmed).join(CACHE_FILE_NAME));
    }

    #[cfg(windows)]
    {
        if let Ok(local) = env::var("LOCALAPPDATA") {
            if !local.trim().is_empty() {
                return Some(
                    PathBuf::from(local)
                        .join("odoo-inspect")
                        .join(CACHE_FILE_NAME),
                );
            }
        }
        Some(
            env::temp_dir()
                .join("odoo-inspect-cache")
                .join(CACHE_FILE_NAME),
        )
    }

    #[cfg(not(windows))]
    {
        if let Ok(xdg) = env::var("XDG_CACHE_HOME") {
            if !xdg.trim().is_empty() {
                return Some(
                    PathBuf::from(xdg)
                        .join("odoo-inspect")
                        .join(CACHE_FILE_NAME),
                );
            }
        }
        if let Ok(home) = env::var("HOME") {
            if !home.trim().is_empty() {
                return Some(
                    PathBuf::from(home)
                        .join(".cache")
                        .join("odoo-inspect")
                        .join(CACHE_FILE_NAME),
                );
            }
        }
        None
    }
}

pub fn load_manifest_cache(path: &Path) -> BTreeMap<String, CachedManifest> {
    let Ok(bytes) = fs::read(path) else {
        return BTreeMap::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn save_manifest_cache(path: &Path, cache: &BTreeMap<String, CachedManifest>) {
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let Ok(bytes) = serde_json::to_vec(cache) else {
        return;
    };
    let tmp = parent.join(format!("{CACHE_FILE_NAME}.{}.tmp", std::process::id()));
    if fs::write(&tmp, bytes).is_err() {
        return;
    }
    #[cfg(windows)]
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}
