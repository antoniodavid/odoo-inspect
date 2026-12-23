use odoo_inspect::graph::ModuleGraph;
use odoo_inspect::verify_cmd::{render_verify_sarif, run_verify};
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
fn verify_combines_refs_views_and_compat_and_renders_valid_sarif() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'version': '16.0.1.0.0', 'depends': []}",
    );
    write_file(
        &root.join("demo_mod/__manifest__.py"),
        "{'name': 'Demo', 'version': '16.0.1.0.0', 'depends': ['base'], 'data': ['views/demo_views.xml']}",
    );
    write_file(
        &root.join("demo_mod/models/demo.py"),
        "from odoo import fields, models\nclass Demo(models.Model):\n    _name = 'demo.item'\n    name = fields.Char()\n",
    );
    write_file(
        &root.join("demo_mod/views/demo_views.xml"),
        r#"<odoo>
    <record id="view_demo_tree" model="ir.ui.view">
        <field name="name">demo.item.tree</field>
        <field name="model">demo.item</field>
        <field name="arch" type="xml">
            <tree>
                <field name="nonexistent_field"/>
            </tree>
        </field>
    </record>
    <record id="view_demo_broken" model="ir.ui.view">
        <field name="name">demo.item.broken</field>
        <field name="model">demo.item</field>
        <field name="inherit_id" ref="base.missing_ref_id"/>
        <field name="arch" type="xml"><form/></field>
    </record>
</odoo>"#,
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: root.to_path_buf(),
        config: None,
        addons_path: vec![root.to_path_buf()],
        odoo_src: None,
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);

    let report = run_verify(&graph, "demo_mod", Some("20.0")).unwrap();
    assert!(!report.ok);
    assert!(!report.refs.ok);
    assert!(!report.views.ok);
    assert!(report.compat.as_ref().is_some_and(|c| !c.ok));

    let sarif_str = render_verify_sarif(&report);
    let v: serde_json::Value = serde_json::from_str(&sarif_str).unwrap();
    assert_eq!(v["version"], "2.1.0");
    assert_eq!(v["runs"][0]["tool"]["driver"]["name"], "odoo-inspect");
    let results = v["runs"][0]["results"].as_array().unwrap();
    assert!(results.len() >= 3, "got results: {results:?}");
    for res in results {
        assert!(res["ruleId"].is_string());
        let level = res["level"].as_str().unwrap();
        assert!(level == "error" || level == "warning");
        assert!(res["message"]["text"].is_string());
        let loc = &res["locations"][0]["physicalLocation"];
        assert!(loc["artifactLocation"]["uri"].is_string());
        assert!(loc["region"]["startLine"].as_u64().unwrap() >= 1);
    }
}
