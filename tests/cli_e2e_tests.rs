use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::tempdir;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_odoo-inspect"))
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

#[test]
fn cli_reports_version_and_handles_invalid_usage() {
    let ver = bin().arg("--version").output().unwrap();
    assert_eq!(ver.status.code(), Some(0));
    let out = String::from_utf8_lossy(&ver.stdout);
    let expected = format!("odoo-inspect {}", env!("CARGO_PKG_VERSION"));
    assert!(out.contains(&expected), "got: {out}");

    let bad_cmd = bin().arg("no-such-command").output().unwrap();
    assert_eq!(bad_cmd.status.code(), Some(2));

    let bad_root = bin()
        .args(["--root", "/nonexistent_odoo_inspect_root_xyz", "env"])
        .output()
        .unwrap();
    assert_eq!(bad_root.status.code(), Some(2));
}

#[test]
fn cli_supports_json_compact_text_and_sarif_verify_exit_codes() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'version': '20.0.1.0.0', 'depends': []}",
    );
    write_file(
        &root.join("base/models/ir_ui_view.py"),
        "from odoo import models\nclass IrUiView(models.Model):\n    _name = 'ir.ui.view'\n",
    );
    write_file(
        &root.join("clean_mod/__manifest__.py"),
        "{'name': 'Clean', 'version': '20.0.1.0.0', 'depends': ['base'], 'data': ['views/v.xml']}",
    );
    write_file(
        &root.join("clean_mod/models/item.py"),
        "from odoo import fields, models\nclass Item(models.Model):\n    _name = 'clean.item'\n    name = fields.Char()\n",
    );
    write_file(
        &root.join("clean_mod/views/v.xml"),
        r#"<odoo>
    <record id="view_clean_list" model="ir.ui.view">
        <field name="name">clean.item.list</field>
        <field name="model">clean.item</field>
        <field name="arch" type="xml"><list><field name="name"/></list></field>
    </record>
</odoo>"#,
    );

    write_file(
        &root.join("broken_mod/__manifest__.py"),
        "{'name': 'Broken', 'version': '20.0.1.0.0', 'depends': ['base'], 'data': ['views/v.xml']}",
    );
    write_file(
        &root.join("broken_mod/views/v.xml"),
        r#"<odoo>
    <record id="view_broken" model="ir.ui.view">
        <field name="name">broken</field>
        <field name="inherit_id" ref="base.does_not_exist"/>
        <field name="arch" type="xml"><form/></field>
    </record>
</odoo>"#,
    );

    // Default format is single-line json-compact; --format json is pretty multi-line
    let default_out = bin()
        .args(["--root", root.to_str().unwrap(), "env"])
        .output()
        .unwrap();
    assert_eq!(default_out.status.code(), Some(0));
    let default_str = String::from_utf8_lossy(&default_out.stdout);
    assert_eq!(default_str.trim().lines().count(), 1);
    let parsed: serde_json::Value = serde_json::from_str(&default_str).unwrap();
    assert!(parsed["addons_paths"].is_array());

    let pretty_out = bin()
        .args(["--root", root.to_str().unwrap(), "--format", "json", "env"])
        .output()
        .unwrap();
    assert_eq!(pretty_out.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&pretty_out.stdout)
            .trim()
            .lines()
            .count()
            > 1
    );

    let text_out = bin()
        .args(["--root", root.to_str().unwrap(), "--format", "text", "env"])
        .output()
        .unwrap();
    assert_eq!(text_out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&text_out.stdout).contains("Root:"));

    // verify clean_mod --format sarif -> exit 0
    let sarif_ok = bin()
        .args([
            "--root",
            root.to_str().unwrap(),
            "--addons-path",
            root.to_str().unwrap(),
            "--format",
            "sarif",
            "verify",
            "clean_mod",
            "--target",
            "20.0",
        ])
        .output()
        .unwrap();
    assert_eq!(sarif_ok.status.code(), Some(0));
    let sarif_val: serde_json::Value = serde_json::from_slice(&sarif_ok.stdout).unwrap();
    assert_eq!(sarif_val["version"], "2.1.0");
    assert_eq!(sarif_val["runs"][0]["results"].as_array().unwrap().len(), 0);

    // verify broken_mod --format text -> exit 1
    let verify_fail = bin()
        .args([
            "--root",
            root.to_str().unwrap(),
            "--addons-path",
            root.to_str().unwrap(),
            "--format",
            "text",
            "verify",
            "broken_mod",
        ])
        .output()
        .unwrap();
    assert_eq!(verify_fail.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&verify_fail.stdout).contains("FAILED"));

    // --format sarif rejected cleanly for non-verify commands
    let sarif_env = bin()
        .args(["--root", root.to_str().unwrap(), "--format", "sarif", "env"])
        .output()
        .unwrap();
    assert_eq!(sarif_env.status.code(), Some(2));
}
