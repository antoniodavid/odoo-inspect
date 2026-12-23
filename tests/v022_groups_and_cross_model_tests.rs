use odoo_inspect::graph::ModuleGraph;
#[cfg(unix)]
use odoo_inspect::symbol_cmd::inspect_field;
use odoo_inspect::workspace::{resolve_workspace, WorkspaceOptions};
use odoo_inspect::xml_index::verify_refs;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::Path;
use tempfile::tempdir;

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

#[test]
fn verify_refs_validates_groups_attributes_in_views_and_qweb() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'version': '16.0.1.0.0', 'depends': [], 'data': ['security/groups.xml']}",
    );
    write_file(
        &root.join("base/security/groups.xml"),
        r#"<odoo>
    <record id="group_user" model="res.groups"><field name="name">User</field></record>
    <record id="group_system" model="res.groups"><field name="name">System</field></record>
</odoo>"#,
    );
    write_file(
        &root.join("base/models/ir_model.py"),
        "from odoo import models\nclass ResGroups(models.Model):\n    _name = 'res.groups'\nclass IrUiView(models.Model):\n    _name = 'ir.ui.view'\n",
    );

    write_file(
        &root.join("other_mod/__manifest__.py"),
        "{'name': 'Other', 'version': '16.0.1.0.0', 'depends': ['base'], 'data': ['security/groups.xml']}",
    );
    write_file(
        &root.join("other_mod/security/groups.xml"),
        r#"<odoo>
    <record id="group_extra" model="res.groups"><field name="name">Extra</field></record>
</odoo>"#,
    );

    write_file(
        &root.join("my_mod/__manifest__.py"),
        "{'name': 'My Mod', 'version': '16.0.1.0.0', 'depends': ['base'], 'data': ['views/views.xml']}",
    );
    write_file(
        &root.join("my_mod/views/views.xml"),
        r#"<odoo>
    <record id="view_demo" model="ir.ui.view">
        <field name="name">demo</field>
        <field name="arch" type="xml">
            <form>
                <field name="x" groups="base.group_user,!base.group_system"/>
                <button name="act" groups="base.nonexistent_group"/>
                <xpath expr="//field[@name='y']" position="attributes">
                    <attribute name="groups">base.missing_attr_group</attribute>
                    <attribute name="groups"/>
                </xpath>
            </form>
        </field>
    </record>
    <template id="tmpl_demo">
        <div t-groups="other_mod.group_extra"/>
    </template>
    <menuitem id="menu_demo" name="Demo" groups="base.group_user,-base.group_system"/>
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
    let vr = verify_refs(&graph, "my_mod").unwrap();

    assert!(!vr.ok);
    let missing_vals: Vec<&str> = vr
        .missing_refs
        .iter()
        .map(|f| f.ref_value.as_str())
        .collect();
    assert!(
        missing_vals.contains(&"base.nonexistent_group"),
        "expected base.nonexistent_group in missing_refs: {missing_vals:?}"
    );
    assert!(
        missing_vals.contains(&"base.missing_attr_group"),
        "expected base.missing_attr_group in missing_refs: {missing_vals:?}"
    );
    assert!(!missing_vals.contains(&"base.group_user"));
    assert!(!missing_vals.contains(&"base.group_system"));
    assert!(!missing_vals.contains(&"-base.group_system"));

    let undeclared_vals: Vec<&str> = vr
        .undeclared_dependencies
        .iter()
        .map(|f| f.ref_value.as_str())
        .collect();
    assert!(
        undeclared_vals.contains(&"other_mod.group_extra"),
        "expected other_mod.group_extra in undeclared_dependencies: {undeclared_vals:?}"
    );
}

#[cfg(unix)]
#[test]
fn field_detects_cross_model_reactive_decorators() {
    let tmp = tempdir().unwrap();
    let base = tmp.path();

    let odoo_src = base.join("odoo/custom/src/odoo");
    let core_addons = odoo_src.join("addons");
    let local_repo = base.join("odoo/custom/src/my_repo");
    let auto_addons = base.join("odoo/auto/addons");
    fs::create_dir_all(&auto_addons).unwrap();

    write_file(
        &odoo_src.join("odoo/release.py"),
        "version_info = (16, 0, 0, 'final', 0, '')\nseries = '16.0'\n",
    );
    write_file(
        &odoo_src.join("odoo/addons/base/__manifest__.py"),
        "{'name': 'Base', 'version': '16.0.1.0.0', 'depends': []}",
    );

    write_file(
        &core_addons.join("stock/__manifest__.py"),
        "{'name': 'Stock', 'version': '16.0.1.0.0', 'depends': ['base']}",
    );
    write_file(
        &core_addons.join("stock/models/stock_move_line.py"),
        r#"
from odoo import fields, models
class StockMoveLine(models.Model):
    _name = "stock.move.line"
    owner_id = fields.Many2one("res.partner")
"#,
    );
    write_file(
        &core_addons.join("stock/models/stock_picking.py"),
        r#"
from odoo import fields, models
class StockPicking(models.Model):
    _name = "stock.picking"
    owner_id = fields.Many2one("res.partner")
    move_line_ids = fields.One2many("stock.move.line", "picking_id")
"#,
    );

    write_file(
        &core_addons.join("sale/__manifest__.py"),
        "{'name': 'Sale', 'version': '16.0.1.0.0', 'depends': ['base']}",
    );
    write_file(
        &core_addons.join("sale/models/sale_order.py"),
        r#"
from odoo import api, fields, models
class SaleOrder(models.Model):
    _name = "sale.order"
    partner_id = fields.Many2one("res.partner")

    @api.depends("partner_id.owner_id")
    def _unrelated(self):
        pass
"#,
    );

    write_file(
        &local_repo.join("custom_iw/__manifest__.py"),
        "{'name': 'Custom IW', 'version': '16.0.1.0.0', 'depends': ['stock']}",
    );
    write_file(
        &local_repo.join("custom_iw/models/stock_picking.py"),
        r#"
from odoo import api, models
class StockPicking(models.Model):
    _inherit = "stock.picking"

    @api.depends("move_line_ids.owner_id")
    def _compute_owner_warning(self):
        pass

    @api.constrains("owner_id", "move_line_ids.owner_id")
    def _check_single_owner(self):
        pass
"#,
    );

    symlink(core_addons.join("stock"), auto_addons.join("stock")).unwrap();
    symlink(core_addons.join("sale"), auto_addons.join("sale")).unwrap();
    symlink(local_repo.join("custom_iw"), auto_addons.join("custom_iw")).unwrap();
    write_file(
        &base.join("odoo/auto/odoo.conf"),
        &format!("[options]\naddons_path = {}\n", auto_addons.display()),
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: local_repo.clone(),
        config: None,
        addons_path: vec![],
        odoo_src: None,
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);
    let report = inspect_field(&graph, "stock.move.line.owner_id", None, true).unwrap();

    let local_repo_canon = fs::canonicalize(&local_repo).unwrap();
    assert_eq!(report.cross_model_reactive_methods.len(), 2);
    let names: Vec<&str> = report
        .cross_model_reactive_methods
        .iter()
        .map(|m| m.name.as_str())
        .collect();
    assert!(names.contains(&"_compute_owner_warning"));
    assert!(names.contains(&"_check_single_owner"));
    assert!(!names.contains(&"_unrelated"));
    for m in &report.cross_model_reactive_methods {
        assert_eq!(m.model, "stock.picking");
        assert_eq!(m.module, "custom_iw");
        assert!(m.is_local);
        assert!(!m.path.contains("auto/addons"));
        assert!(m.path.starts_with(local_repo_canon.to_str().unwrap()));
    }
}
