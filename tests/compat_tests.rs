use odoo_inspect::compat_cmd::check_compat;
use odoo_inspect::graph::ModuleGraph;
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
fn check_compat_flags_v16_to_v20_breaking_changes_and_lists_migrations() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("legacy_mod/__manifest__.py"),
        "{'name': 'Legacy', 'version': '16.0.1.0.0', 'depends': [], 'data': ['views/v.xml', 'security/ir.model.access.csv']}",
    );
    write_file(
        &root.join("legacy_mod/views/v.xml"),
        r#"<odoo>
    <record id="v_tree" model="ir.ui.view">
        <field name="name">demo.tree</field>
        <field name="model">demo.model</field>
        <field name="arch" type="xml">
            <tree>
                <field name="x" attrs="{'invisible': [('state', '=', 'done')]}" states="draft"/>
            </tree>
        </field>
    </record>
    <record id="act_demo" model="ir.actions.act_window">
        <field name="name">Demo</field>
        <field name="res_model">demo.model</field>
        <field name="view_mode">tree,form</field>
    </record>
</odoo>"#,
    );
    write_file(
        &root.join("legacy_mod/security/ir.model.access.csv"),
        "id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink\n",
    );
    write_file(
        &root.join("legacy_mod/models/demo.py"),
        r#"
from odoo import models

class Demo(models.Model):
    _name = "demo.model"
    _sql_constraints = [("uniq_name", "unique(name)", "Unique")]

    def check(self):
        return self.env.user.groups_id
"#,
    );
    write_file(
        &root.join("legacy_mod/static/src/comp.js"),
        r#"
import { useState } from "@web/owl2";
export class Foo extends Component {
    static props = {};
    setup() {
        const bus = useService("bus_service");
        const s = useState({});
    }
}
"#,
    );
    write_file(
        &root.join("legacy_mod/static/src/comp.xml"),
        r#"<templates owl="1"><t t-name="legacy_mod.Foo"><div/></t></templates>"#,
    );
    write_file(
        &root.join("legacy_mod/migrations/16.0.1.0.1/post-migrate.py"),
        "def migrate(cr, version): pass\n",
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: root.to_path_buf(),
        config: None,
        addons_path: vec![root.to_path_buf()],
        odoo_src: None,
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);

    let r20 = check_compat(&graph, "legacy_mod", "20.0").unwrap();
    assert!(!r20.ok);
    assert!(r20.errors_count >= 5, "findings: {:?}", r20.findings);
    assert!(r20.warnings_count >= 4, "findings: {:?}", r20.findings);
    let rules: Vec<&str> = r20.findings.iter().map(|f| f.rule.as_str()).collect();
    for expected in [
        "xml_attrs_states_removed",
        "xml_tree_to_list",
        "owl3_usestate_removed",
        "owl3_bus_service_to_plugin",
        "manifest_version_series",
        "py_sql_constraints_deprecated",
        "py_users_groups_id",
        "security_legacy_access_csv",
        "qweb_owl1_attr",
        "owl3_props_useprops",
    ] {
        assert!(
            rules.contains(&expected),
            "missing rule {expected} in {rules:?}"
        );
    }
    assert_eq!(r20.migrations.len(), 1);
    assert_eq!(r20.migrations[0].version, "16.0.1.0.1");
    assert_eq!(r20.migrations[0].stage, "post");

    let r16 = check_compat(&graph, "legacy_mod", "16.0").unwrap();
    assert!(r16.ok, "expected OK for 16.0, got: {:?}", r16.findings);
    assert_eq!(r16.errors_count, 0);
    assert_eq!(r16.warnings_count, 0);
}

#[test]
fn check_compat_clean_for_modern_odoo20_module() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("modern_mod/__manifest__.py"),
        "{'name': 'Modern', 'version': '20.0.1.0.0', 'depends': [], 'data': ['views/v.xml', 'security/ir.access.csv']}",
    );
    write_file(
        &root.join("modern_mod/views/v.xml"),
        r#"<odoo>
    <record id="v_list" model="ir.ui.view">
        <field name="name">demo.list</field>
        <field name="model">demo.model</field>
        <field name="arch" type="xml">
            <list>
                <field name="name" invisible="state == 'done'"/>
            </list>
        </field>
    </record>
</odoo>"#,
    );
    write_file(
        &root.join("modern_mod/security/ir.access.csv"),
        "id,name,model_id,group_id/id,operation,domain\n",
    );
    write_file(
        &root.join("modern_mod/models/demo.py"),
        r#"
from odoo import models

class Demo(models.Model):
    _name = "demo.model"
    _uniq = models.Constraint("UNIQUE(name)", "Unique")
"#,
    );
    write_file(
        &root.join("modern_mod/static/src/comp.js"),
        r#"
import { Component, signal, useProps } from "@odoo/owl";
export class ModernComp extends Component {
    props = useProps();
    count = signal(0);
}
"#,
    );
    write_file(
        &root.join("modern_mod/static/src/comp.xml"),
        r#"<templates><t t-name="modern_mod.ModernComp"><div/></t></templates>"#,
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: root.to_path_buf(),
        config: None,
        addons_path: vec![root.to_path_buf()],
        odoo_src: None,
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);

    let report = check_compat(&graph, "modern_mod", "20.0").unwrap();
    assert!(report.ok, "unexpected findings: {:?}", report.findings);
    assert_eq!(report.errors_count, 0);
    assert_eq!(report.warnings_count, 0);
}
