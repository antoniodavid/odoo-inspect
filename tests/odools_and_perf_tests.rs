use odoo_inspect::workspace::{
    parse_odools_toml, render_odools_toml, resolve_workspace, WorkspaceOptions,
};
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
fn resolves_workspace_from_odools_toml_when_no_odoo_conf() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let odoo_dir = root.join("odoo");
    let extra_dir = root.join("extra");

    write_file(
        &odoo_dir.join("odoo/release.py"),
        "version_info = (18, 0, 0, 'final', 0, '')\nseries = '18.0'\n",
    );
    write_file(
        &odoo_dir.join("addons/stock/__manifest__.py"),
        "{'name': 'Stock', 'version': '18.0.1.0.0', 'depends': []}",
    );
    write_file(
        &odoo_dir.join("odoo/addons/base/__manifest__.py"),
        "{'name': 'Base', 'version': '18.0.1.0.0', 'depends': []}",
    );
    write_file(
        &extra_dir.join("my_mod/__manifest__.py"),
        "{'name': 'My Mod', 'version': '18.0.1.0.0', 'depends': ['stock']}",
    );
    write_file(
        &root.join("odools.toml"),
        &format!(
            "[[config]]\nname = \"default\"\nodoo_path = '{}'\naddons_paths = [\n    '{}',\n]\n",
            odoo_dir.display(),
            extra_dir.display()
        ),
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: root.to_path_buf(),
        config: None,
        addons_path: vec![],
        odoo_src: None,
    })
    .unwrap();

    assert_eq!(ws.source_kind, "odools_toml");
    assert_eq!(ws.odoo_src, Some(fs::canonicalize(&odoo_dir).unwrap()));
    assert!(ws.odools_toml.is_some());
    assert!(ws
        .addons_paths
        .contains(&fs::canonicalize(&extra_dir).unwrap()));
    assert!(ws
        .addons_paths
        .contains(&fs::canonicalize(odoo_dir.join("addons")).unwrap()));
    assert!(ws
        .addons_paths
        .contains(&fs::canonicalize(odoo_dir.join("odoo/addons")).unwrap()));
}

#[test]
fn init_odools_renders_valid_config_without_container_paths() {
    let tmp = tempdir().unwrap();
    let base = tmp.path();
    let odoo_src = base.join("odoo/custom/src/odoo");
    let auto_addons = base.join("odoo/auto/addons");
    fs::create_dir_all(&auto_addons).unwrap();
    write_file(
        &odoo_src.join("odoo/release.py"),
        "version_info = (20, 0, 0, 'final', 0, '')\nseries = '20.0'\n",
    );
    write_file(
        &base.join("odoo/auto/odoo.conf"),
        "[options]\naddons_path = /opt/odoo/auto/addons\n",
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: base.to_path_buf(),
        config: None,
        addons_path: vec![],
        odoo_src: None,
    })
    .unwrap();
    let toml = render_odools_toml(&ws);
    assert!(toml.contains("[[config]]"));
    assert!(toml.contains("odoo_path ="));
    assert!(toml.contains("addons_paths ="));
    assert!(!toml.contains("/opt/odoo/"));
    assert!(!toml.contains(r"\\?\"));

    let generated = base.join("generated_odools.toml");
    fs::write(&generated, &toml).unwrap();
    let (parsed_odoo, parsed_addons) = parse_odools_toml(&generated).unwrap();

    let expected_odoo = fs::canonicalize(&odoo_src).unwrap();
    let expected_auto = fs::canonicalize(&auto_addons).unwrap();
    assert_eq!(
        parsed_odoo.and_then(|p| fs::canonicalize(p).ok()),
        Some(expected_odoo)
    );
    assert!(parsed_addons
        .iter()
        .any(|p| fs::canonicalize(p).ok().as_ref() == Some(&expected_auto)));
}
