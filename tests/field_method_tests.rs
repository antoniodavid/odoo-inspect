use odoo_inspect::graph::ModuleGraph;
use odoo_inspect::symbol_cmd::inspect_field;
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
fn traces_field_overrides_reactive_decorators_and_view_usages() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(&root.join("base/__manifest__.py"), "{'name': 'Base', 'depends': []}");
    write_file(
        &root.join("mod_a/__manifest__.py"),
        "{'name': 'Mod A', 'depends': ['base'], 'data': ['views/item_views.xml']}",
    );
    write_file(
        &root.join("mod_a/models/item.py"),
        r#"
from odoo import api, fields, models

class DemoItem(models.Model):
    _name = "demo.item"
    amount = fields.Float(compute="_compute_amount", store=False)

    @api.depends("qty", "price")
    def _compute_amount(self):
        for r in self:
            r.amount = 0.0
"#,
    );
    write_file(
        &root.join("mod_a/views/item_views.xml"),
        r#"<odoo>
    <record id="demo_item_form" model="ir.ui.view">
        <field name="name">demo.item.form</field>
        <field name="model">demo.item</field>
        <field name="arch" type="xml">
            <form><field name="amount" readonly="amount == 0"/></form>
        </field>
    </record>
</odoo>"#,
    );

    write_file(
        &root.join("mod_b/__manifest__.py"),
        "{'name': 'Mod B', 'depends': ['mod_a'], 'data': ['views/item_ext.xml']}",
    );
    write_file(
        &root.join("mod_b/models/item.py"),
        r#"
from odoo import api, fields, models

class DemoItemExt(models.Model):
    _inherit = "demo.item"
    amount = fields.Float(store=True, groups="base.group_system")

    @api.constrains("amount")
    def _check_amount(self):
        pass
"#,
    );
    write_file(
        &root.join("mod_b/views/item_ext.xml"),
        r#"<odoo>
    <record id="demo_item_form_ext" model="ir.ui.view">
        <field name="name">demo.item.form.ext</field>
        <field name="inherit_id" ref="mod_a.demo_item_form"/>
        <field name="arch" type="xml">
            <xpath expr="//field[@name='amount']" position="attributes">
                <attribute name="invisible">amount &lt; 0</attribute>
            </xpath>
        </field>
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
    let report = inspect_field(&graph, "demo.item.amount", Some("mod_a")).unwrap();

    assert_eq!(report.definitions.len(), 2);
    assert_eq!(report.definitions[0].module, "mod_a");
    assert_eq!(report.definitions[0].info.store, Some(false));
    assert_eq!(report.definitions[1].module, "mod_b");
    assert_eq!(report.definitions[1].info.store, Some(true));
    assert_eq!(
        report.definitions[1].info.groups.as_deref(),
        Some("base.group_system")
    );

    assert_eq!(report.reactive_methods.len(), 2);
    assert!(report.reactive_methods.iter().any(|m| m.name == "_compute_amount"));
    assert!(report.reactive_methods.iter().any(|m| m.name == "_check_amount"));

    assert!(report.view_usages_count >= 2);
    assert!(report.view_usages.iter().any(|u| u.xmlid == "mod_a.demo_item_form"));
    assert!(report.view_usages.iter().any(|u| u.xmlid == "mod_b.demo_item_form_ext"));
}
