use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use tree_sitter::{Parser, Tree};

thread_local! {
    static PY_PARSER: RefCell<Option<Parser>> = RefCell::new({
        let mut parser = Parser::new();
        let lang = tree_sitter_python::LANGUAGE.into();
        if parser.set_language(&lang).is_ok() {
            Some(parser)
        } else {
            None
        }
    });
}

/// Parse Python source using a thread-local `tree_sitter::Parser` initialized once per thread.
pub fn parse_python(source: &str) -> Option<Tree> {
    PY_PARSER.with(|cell| {
        let mut opt = cell.borrow_mut();
        let parser = opt.as_mut()?;
        parser.parse(source, None)
    })
}

/// Recursively walk `root` without `.gitignore` rule evaluation overhead.
///
/// Skips hidden entries (names starting with `.`), symlinked directories (to prevent cycles),
/// and any directory name listed in `skip_dirs`. Returns regular files matching `extensions`
/// whose filename is not in `skip_names`, sorted deterministically.
pub fn walk_files_fast(
    root: &Path,
    skip_dirs: &[&str],
    extensions: &[&str],
    skip_names: &[&str],
) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if !root.is_dir() {
        return files;
    }
    walk_recursive(root, skip_dirs, extensions, skip_names, &mut files);
    files.sort();
    files
}

fn walk_recursive(
    dir: &Path,
    skip_dirs: &[&str],
    extensions: &[&str],
    skip_names: &[&str],
    out: &mut Vec<PathBuf>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if ft.is_dir() {
            if skip_dirs.contains(&name) {
                continue;
            }
            walk_recursive(&path, skip_dirs, extensions, skip_names, out);
        } else if ft.is_file() {
            if skip_names.contains(&name) {
                continue;
            }
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if extensions.contains(&ext) {
                    out.push(path);
                }
            }
        } else if ft.is_symlink() {
            // Preserve regular-file symlink support while never descending into symlinked dirs.
            if let Ok(meta) = fs::metadata(&path) {
                if meta.is_file() && !skip_names.contains(&name) {
                    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                        if extensions.contains(&ext) {
                            out.push(path);
                        }
                    }
                }
            }
        }
    }
}
