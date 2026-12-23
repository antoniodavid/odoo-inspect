use odoo_inspect::graph::ModuleGraph;
use odoo_inspect::workspace::{resolve_workspace, WorkspaceOptions};
use serde_json::Value;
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
fn v060_deps_omits_search_universe_by_default_and_filters_non_installable() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'version': '20.0.1.0.0', 'depends': []}",
    );
    write_file(
        &root.join("my_mod/__manifest__.py"),
        "{'name': 'My Mod', 'version': '20.0.1.0.0', 'depends': ['base']}",
    );
    write_file(
        &root.join("disabled_mod/__manifest__.py"),
        "{'name': 'Disabled', 'version': '20.0.1.0.0', 'depends': ['base'], 'installable': False}",
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: root.to_path_buf(),
        config: None,
        addons_path: vec![root.to_path_buf()],
        odoo_src: None,
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);
    assert!(!graph.modules.contains_key("disabled_mod"));
    assert_eq!(graph.non_installable_modules, vec!["disabled_mod"]);
    assert!(graph.has_local_modules());

    let out = bin()
        .args([
            "--root",
            root.to_str().unwrap(),
            "--addons-path",
            root.to_str().unwrap(),
            "deps",
            "my_mod",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let s = String::from_utf8_lossy(&out.stdout);
    assert_eq!(s.trim().lines().count(), 1, "default must be compact JSON");
    let v: Value = serde_json::from_str(&s).unwrap();
    assert_eq!(v["search_universe_count"], 2);
    assert!(v.get("search_universe").is_none());
    assert!(v.get("missing_depends").is_none());

    let with_u = bin()
        .args([
            "--root",
            root.to_str().unwrap(),
            "--addons-path",
            root.to_str().unwrap(),
            "deps",
            "my_mod",
            "--with-universe",
        ])
        .output()
        .unwrap();
    assert_eq!(with_u.status.code(), Some(0));
    let vu: Value = serde_json::from_slice(&with_u.stdout).unwrap();
    assert_eq!(vu["search_universe"].as_array().unwrap().len(), 2);
}

#[test]
fn v060_model_summary_section_filters_and_omit_nulls() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'version': '20.0.1.0.0', 'depends': []}",
    );
    write_file(
        &root.join("demo/__manifest__.py"),
        "{'name': 'Demo', 'version': '20.0.1.0.0', 'depends': ['base'], 'data': ['security/ir.access.csv']}",
    );
    write_file(
        &root.join("demo/models/item.py"),
        r#"
from odoo import fields, models
class Item(models.Model):
    _name = 'demo.item'
    _uniq_code = models.Constraint('UNIQUE(name)', 'unique')
    name = fields.Char()
    code = fields.Char()
    def action_ping(self):
        return True
"#,
    );
    write_file(
        &root.join("demo/security/ir.access.csv"),
        "id,name,model_id,group_id/id,operation,domain\nacc_item,item,demo.item,base.group_user,r,\n",
    );

    let full = bin()
        .args([
            "--root",
            root.to_str().unwrap(),
            "--addons-path",
            root.to_str().unwrap(),
            "model",
            "demo.item",
        ])
        .output()
        .unwrap();
    assert_eq!(full.status.code(), Some(0));
    let vf: Value = serde_json::from_slice(&full.stdout).unwrap();
    let first_field = &vf["contributions"][0]["fields"][0];
    assert!(
        first_field.get("compute").is_none(),
        "null Option fields must be omitted: {first_field}"
    );
    assert!(
        first_field.get("comodel_name").is_none(),
        "null Option fields must be omitted: {first_field}"
    );

    let summary = bin()
        .args([
            "--root",
            root.to_str().unwrap(),
            "--addons-path",
            root.to_str().unwrap(),
            "model",
            "demo.item",
            "--summary",
        ])
        .output()
        .unwrap();
    assert_eq!(summary.status.code(), Some(0));
    let vs: Value = serde_json::from_slice(&summary.stdout).unwrap();
    let sc = &vs["contributions"][0];
    assert_eq!(sc["fields_count"], 2);
    assert_eq!(sc["methods_count"], 1);
    assert_eq!(sc["constraints_count"], 1);
    assert!(sc.get("fields").is_none());
    assert!(sc.get("methods").is_none());
    assert!(sc.get("constraints").is_none());
    assert!(vs.get("acl_rows").is_none());

    let sec = bin()
        .args([
            "--root",
            root.to_str().unwrap(),
            "--addons-path",
            root.to_str().unwrap(),
            "model",
            "demo.item",
            "--section",
            "methods,constraints",
        ])
        .output()
        .unwrap();
    assert_eq!(sec.status.code(), Some(0));
    let vsec: Value = serde_json::from_slice(&sec.stdout).unwrap();
    let mc = &vsec["contributions"][0];
    assert_eq!(mc["methods"].as_array().unwrap().len(), 1);
    assert_eq!(mc["constraints"].as_array().unwrap().len(), 1);
    assert_eq!(mc["fields_count"], 2);
    assert!(mc.get("fields").is_none());
    assert!(vsec.get("acl_rows").is_none());
}

#[test]
fn v060_check_compat_groups_json_and_text_but_keeps_per_line_sarif() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'version': '16.0.1.0.0', 'depends': []}",
    );
    write_file(
        &root.join("legacy/__manifest__.py"),
        "{'name': 'Legacy', 'version': '16.0.1.0.0', 'depends': ['base'], 'data': ['views/v.xml']}",
    );
    write_file(
        &root.join("legacy/views/v.xml"),
        r#"<odoo>
    <record id="view_a" model="ir.ui.view">
        <field name="name">a</field>
        <field name="arch" type="xml">
            <tree>
                <field name="x"/>
            </tree>
        </field>
    </record>
    <record id="view_b" model="ir.ui.view">
        <field name="name">b</field>
        <field name="arch" type="xml">
            <tree>
                <field name="y"/>
            </tree>
        </field>
    </record>
</odoo>"#,
    );

    let json_out = bin()
        .args([
            "--root",
            root.to_str().unwrap(),
            "--addons-path",
            root.to_str().unwrap(),
            "check-compat",
            "legacy",
            "--target",
            "20.0",
        ])
        .output()
        .unwrap();
    let vj: Value = serde_json::from_slice(&json_out.stdout).unwrap();
    let tree_findings: Vec<&Value> = vj["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["rule"] == "xml_tree_to_list")
        .collect();
    assert_eq!(tree_findings.len(), 1, "expected grouped finding: {vj}");
    assert_eq!(tree_findings[0]["lines"].as_array().unwrap().len(), 2);

    let text_out = bin()
        .args([
            "--root",
            root.to_str().unwrap(),
            "--addons-path",
            root.to_str().unwrap(),
            "--format",
            "text",
            "check-compat",
            "legacy",
            "--target",
            "20.0",
        ])
        .output()
        .unwrap();
    let ts = String::from_utf8_lossy(&text_out.stdout);
    assert!(ts.contains("[2x]"), "expected [2x] in grouped text: {ts}");

    let sarif_out = bin()
        .args([
            "--root",
            root.to_str().unwrap(),
            "--addons-path",
            root.to_str().unwrap(),
            "--format",
            "sarif",
            "check-compat",
            "legacy",
            "--target",
            "20.0",
        ])
        .output()
        .unwrap();
    let vs: Value = serde_json::from_slice(&sarif_out.stdout).unwrap();
    let sarif_tree: Vec<&Value> = vs["runs"][0]["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["ruleId"] == "xml_tree_to_list")
        .collect();
    assert_eq!(
        sarif_tree.len(),
        2,
        "SARIF must stay per-line for Code Scanning annotations"
    );
}

#[test]
fn v060_inventory_commands_default_to_local_scope_and_allow_all() {
    let tmp = tempdir().unwrap();
    let ext = tmp.path().join("ext_addons");
    let local = tmp.path().join("local_addons");

    write_file(
        &ext.join("ext_mod/__manifest__.py"),
        "{'name': 'Ext', 'version': '20.0.1.0.0', 'depends': [], 'assets': {'web.assets_backend': ['ext_mod/static/src/a.js']}}",
    );
    write_file(
        &ext.join("ext_mod/controllers/main.py"),
        "from odoo import http\nclass ExtCtrl(http.Controller):\n    @http.route('/ext/ping', type='http', auth='public')\n    def ping(self):\n        return 'ok'\n",
    );
    write_file(
        &ext.join("ext_mod/models/cfg.py"),
        "from odoo import models\nclass ExtCfg(models.Model):\n    _name = 'ext.cfg'\n    def go(self):\n        return self.env['ir.config_parameter'].get_param('ext.key')\n",
    );
    write_file(
        &ext.join("ext_mod/models/wiz.py"),
        "from odoo import models\nclass ExtWiz(models.TransientModel):\n    _name = 'ext.wiz'\n",
    );

    write_file(
        &local.join("loc_mod/__manifest__.py"),
        "{'name': 'Local', 'version': '20.0.1.0.0', 'depends': ['ext_mod'], 'assets': {'web.assets_backend': ['loc_mod/static/src/b.js']}}",
    );
    write_file(
        &local.join("loc_mod/controllers/main.py"),
        "from odoo import http\nclass LocCtrl(http.Controller):\n    @http.route('/loc/ping', type='http', auth='user')\n    def ping(self):\n        return 'ok'\n",
    );
    write_file(
        &local.join("loc_mod/models/cfg.py"),
        "from odoo import models\nclass LocCfg(models.Model):\n    _name = 'loc.cfg'\n    def go(self):\n        return self.env['ir.config_parameter'].get_param('loc.key')\n",
    );
    write_file(
        &local.join("loc_mod/models/wiz.py"),
        "from odoo import models\nclass LocWiz(models.TransientModel):\n    _name = 'loc.wiz'\n",
    );

    for (cmd, key_field, expected_local, expected_all) in [
        ("owl", "asset_entries", 1, 2),
        ("routes", "routes", 1, 2),
        ("automations", "wizards", 1, 2),
        ("config", "occurrences", 1, 2),
    ] {
        let local_out = bin()
            .args([
                "--root",
                local.to_str().unwrap(),
                "--addons-path",
                ext.to_str().unwrap(),
                "--addons-path",
                local.to_str().unwrap(),
                cmd,
            ])
            .output()
            .unwrap();
        assert_eq!(local_out.status.code(), Some(0), "cmd={cmd}");
        let vl: Value = serde_json::from_slice(&local_out.stdout).unwrap();
        assert_eq!(vl["only_local"], true, "cmd={cmd} must default local: {vl}");
        assert_eq!(
            vl[key_field].as_array().unwrap().len(),
            expected_local,
            "cmd={cmd}: {vl}"
        );

        let all_out = bin()
            .args([
                "--root",
                local.to_str().unwrap(),
                "--addons-path",
                ext.to_str().unwrap(),
                "--addons-path",
                local.to_str().unwrap(),
                cmd,
                "--all",
            ])
            .output()
            .unwrap();
        assert_eq!(all_out.status.code(), Some(0), "cmd={cmd} --all");
        let va: Value = serde_json::from_slice(&all_out.stdout).unwrap();
        assert_eq!(va["only_local"], false, "cmd={cmd} --all: {va}");
        assert_eq!(
            va[key_field].as_array().unwrap().len(),
            expected_all,
            "cmd={cmd} --all: {va}"
        );
    }
}
