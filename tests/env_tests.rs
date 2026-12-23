use odoo_inspect::env_cmd::build_env_report;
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
fn resolves_standard_odoo_conf_host_paths() {
    let tmp = tempdir().unwrap();
    let addons = tmp.path().join("custom_addons");
    let odoo_src = tmp.path().join("odoo");
    write_file(
        &odoo_src.join("odoo/release.py"),
        "version_info = (18, 0, 0, 'final', 0, '')\n",
    );
    write_file(
        &addons.join("my_mod/__manifest__.py"),
        "{'name': 'My Mod', 'version': '18.0.1.0.0', 'depends': ['base']}\n",
    );
    let conf = tmp.path().join("odoo.conf");
    write_file(
        &conf,
        &format!(
            "[options]\naddons_path = {},{}\n",
            addons.display(),
            odoo_src.join("addons").display()
        ),
    );
    fs::create_dir_all(odoo_src.join("addons")).unwrap();

    let ws = resolve_workspace(&WorkspaceOptions {
        root: addons.clone(),
        config: None,
        addons_path: vec![],
        odoo_src: None,
    })
    .unwrap();
    assert_eq!(ws.source_kind, "odoo_conf");
    assert_eq!(ws.addons_paths.len(), 2);
    assert!(ws.remappings.is_empty());

    let report = build_env_report(&ws);
    assert_eq!(report.release_series.as_deref(), Some("18.0"));
    assert_eq!(report.edition, "community");
    assert!(report.discrepancies.is_empty());
}

#[test]
fn remaps_doodba_container_path_in_odoo_conf() {
    let tmp = tempdir().unwrap();
    let dr = tmp.path();
    let auto_addons = dr.join("odoo/auto/addons");
    fs::create_dir_all(&auto_addons).unwrap();
    let core = dr.join("odoo/custom/src/odoo");
    write_file(
        &core.join("odoo/release.py"),
        "version_info = (20, 0, 0, 'final', 0, '')\n",
    );
    let repo = dr.join("odoo/custom/src/my-repo");
    write_file(
        &repo.join("agent_core/__manifest__.py"),
        "{'name': 'Agent Core', 'version': '20.0.1.0.0', 'depends': ['base']}\n",
    );
    write_file(
        &dr.join("odoo/auto/odoo.conf"),
        "[options]\naddons_path = /opt/odoo/auto/addons\n",
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: repo,
        config: None,
        addons_path: vec![],
        odoo_src: None,
    })
    .unwrap();
    assert_eq!(ws.source_kind, "odoo_conf");
    assert_eq!(ws.remappings.len(), 1);
    assert_eq!(ws.remappings[0].from, "/opt/odoo/auto/addons");
    assert_eq!(ws.remappings[0].to, fs::canonicalize(&auto_addons).unwrap());

    let report = build_env_report(&ws);
    assert_eq!(report.release_series.as_deref(), Some("20.0"));
    assert!(report.discrepancies.is_empty());
}

#[test]
fn parses_doodba_addons_yaml_ignoring_commented_repos() {
    let tmp = tempdir().unwrap();
    let dr = tmp.path();
    let src = dr.join("odoo/custom/src");
    write_file(
        &src.join("addons.yaml"),
        "# enterprise:\n#   - \"*\"\nmy-addons:\n  - \"*\"\n",
    );
    write_file(
        &src.join("my-addons/mod_a/__manifest__.py"),
        "{'name': 'Mod A', 'version': '16.0.1.0.0'}\n",
    );
    fs::create_dir_all(src.join("enterprise/ent_mod")).unwrap();
    write_file(
        &src.join("odoo/odoo/release.py"),
        "version_info = (16, 0, 0, 'final', 0, '')\n",
    );
    fs::create_dir_all(src.join("odoo/addons")).unwrap();

    let ws = resolve_workspace(&WorkspaceOptions {
        root: src.join("my-addons"),
        config: None,
        addons_path: vec![],
        odoo_src: None,
    })
    .unwrap();
    assert_eq!(ws.source_kind, "doodba_addons_yaml");
    assert!(ws
        .addons_paths
        .iter()
        .all(|p| !p.to_string_lossy().contains("enterprise")));

    let report = build_env_report(&ws);
    assert_eq!(report.edition, "community");
    assert!(report.enterprise_present_inactive);
}

#[test]
fn detects_release_vs_manifest_discrepancy() {
    let tmp = tempdir().unwrap();
    let odoo_src = tmp.path().join("odoo");
    write_file(
        &odoo_src.join("odoo/release.py"),
        "version_info = (20, 0, 0, 'final', 0, '')\n",
    );
    let repo = tmp.path().join("repo");
    write_file(
        &repo.join("old_addon/__manifest__.py"),
        "{'name': 'Old', 'version': '18.0.1.2.0', 'depends': ['base']}\n",
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: repo,
        config: None,
        addons_path: vec![],
        odoo_src: Some(odoo_src),
    })
    .unwrap();
    let report = build_env_report(&ws);
    assert_eq!(report.release_series.as_deref(), Some("20.0"));
    assert_eq!(report.discrepancies.len(), 1);
    assert_eq!(report.discrepancies[0].kind, "release_vs_manifest");
}

#[test]
fn warns_when_odoo_core_source_is_missing() {
    let tmp = tempdir().unwrap();
    let repo = tmp.path().join("lonely");
    write_file(
        &repo.join("demo_mod/__manifest__.py"),
        "{'name': 'Demo', 'version': '19.0.1.0.0'}\n",
    );
    let ws = resolve_workspace(&WorkspaceOptions {
        root: repo,
        config: None,
        addons_path: vec![],
        odoo_src: None,
    })
    .unwrap();
    assert_eq!(ws.source_kind, "fallback_local");
    assert!(ws.odoo_src.is_none());
    assert!(ws.warnings.iter().any(|w| w.contains("release.py")));
}
