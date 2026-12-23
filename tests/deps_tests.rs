use odoo_inspect::graph::ModuleGraph;
use odoo_inspect::manifest::{parse_manifest_str, AutoInstall};
use odoo_inspect::workspace::{resolve_workspace, WorkspaceOptions};
use std::fs;
use std::path::Path;
use tempfile::tempdir;

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

#[test]
fn parses_multiline_manifest_with_comments_tuples_and_concat() {
    let src = r#"
# Header comment
{
    "name": "My "
            "Module",
    'version': '20.0.1.2.0',
    "license": "AGPL-3",
    "depends": (
        "base",  # core
        "stock",
    ),
    "auto_install": ["sale", "stock"],
    "data": [
        "security/ir.access.csv",
        "views/my_views.xml",
    ],
    "installable": True,
}
"#;
    let m = parse_manifest_str(src).unwrap();
    assert_eq!(m.name.as_deref(), Some("My Module"));
    assert_eq!(m.version.as_deref(), Some("20.0.1.2.0"));
    assert_eq!(m.depends, vec!["base", "stock"]);
    assert_eq!(
        m.auto_install,
        AutoInstall::Modules(vec!["sale".to_string(), "stock".to_string()])
    );
    assert_eq!(m.security_files, vec!["security/ir.access.csv"]);
    assert!(m.installable);
}

#[test]
fn builds_topological_closure_bridges_and_reverse_deps() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'depends': []}",
    );
    write_file(
        &root.join("sale/__manifest__.py"),
        "{'name': 'Sale', 'depends': ['base']}",
    );
    write_file(
        &root.join("stock/__manifest__.py"),
        "{'name': 'Stock', 'depends': ['base']}",
    );
    write_file(
        &root.join("sale_stock/__manifest__.py"),
        "{'name': 'Sale Stock', 'depends': ['sale', 'stock'], 'auto_install': True}",
    );
    write_file(
        &root.join("custom_app/__manifest__.py"),
        "{'name': 'Custom', 'depends': ['sale', 'stock', 'ghost_mod']}",
    );
    write_file(
        &root.join("custom_ext/__manifest__.py"),
        "{'name': 'Ext', 'depends': ['custom_app']}",
    );
    write_file(
        &root.join("unrelated/__manifest__.py"),
        "{'name': 'Unrelated', 'depends': ['base']}",
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: root.to_path_buf(),
        config: None,
        addons_path: vec![root.to_path_buf()],
        odoo_src: None,
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);
    let report = graph.deps_report("custom_app").unwrap();

    assert_eq!(report.transitive_depends, vec!["base", "sale", "stock"]);
    assert_eq!(report.missing_depends, vec!["ghost_mod"]);
    assert_eq!(report.auto_install_bridges, vec!["sale_stock"]);
    assert_eq!(report.reverse_depends_direct, vec!["custom_ext"]);
    assert!(!report.search_universe.iter().any(|m| m.name == "unrelated"));
}

#[test]
fn handles_dependency_cycles_without_panicking() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    write_file(
        &root.join("mod_a/__manifest__.py"),
        "{'name': 'A', 'depends': ['mod_b']}",
    );
    write_file(
        &root.join("mod_b/__manifest__.py"),
        "{'name': 'B', 'depends': ['mod_a']}",
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: root.to_path_buf(),
        config: None,
        addons_path: vec![root.to_path_buf()],
        odoo_src: None,
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);
    let report = graph.deps_report("mod_a").unwrap();
    assert_eq!(report.transitive_depends, vec!["mod_b"]);
}
