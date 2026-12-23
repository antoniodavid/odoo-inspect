use odoo_inspect::graph::ModuleGraph;
use odoo_inspect::verify_views_cmd::verify_views;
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
fn verify_views_catches_missing_fields_and_broken_xpaths_without_false_positives() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'version': '16.0.1.0.0', 'depends': []}",
    );
    write_file(
        &root.join("base/models/core.py"),
        r#"
from odoo import fields, models

class MailThread(models.AbstractModel):
    _name = "mail.thread"
    message_ids = fields.One2many("mail.message", "res_id")

class ResPartner(models.Model):
    _name = "res.partner"
    name = fields.Char()
"#,
    );

    write_file(
        &root.join("stock/__manifest__.py"),
        "{'name': 'Stock', 'version': '16.0.1.0.0', 'depends': ['base'], 'data': ['views/stock_views.xml']}",
    );
    write_file(
        &root.join("stock/models/stock.py"),
        r#"
from odoo import fields, models

class StockMove(models.Model):
    _name = "stock.move"
    product_id = fields.Many2one("product.product")
    qty = fields.Float()

class StockPicking(models.Model):
    _name = "stock.picking"
    _inherit = ["mail.thread"]
    partner_id = fields.Many2one("res.partner")
    move_ids = fields.One2many("stock.move", "picking_id")
"#,
    );
    write_file(
        &root.join("stock/views/stock_views.xml"),
        r#"<odoo>
    <record id="view_picking_form" model="ir.ui.view">
        <field name="name">stock.picking.form</field>
        <field name="model">stock.picking</field>
        <field name="arch" type="xml">
            <form>
                <field name="partner_id"/>
                <page name="ops">
                    <field name="move_ids">
                        <tree>
                            <field name="product_id"/>
                        </tree>
                    </field>
                </page>
            </form>
        </field>
    </record>
</odoo>"#,
    );

    write_file(
        &root.join("my_mod/__manifest__.py"),
        "{'name': 'My Mod', 'version': '16.0.1.0.0', 'depends': ['stock'], 'data': ['views/picking_ext.xml']}",
    );
    write_file(
        &root.join("my_mod/views/picking_ext.xml"),
        r#"<odoo>
    <record id="view_picking_form_ext" model="ir.ui.view">
        <field name="name">stock.picking.form.ext</field>
        <field name="inherit_id" ref="stock.view_picking_form"/>
        <field name="arch" type="xml">
            <field name="partner_id" position="after">
                <field name="message_ids"/>
                <field name="id"/>
                <field name="display_name"/>
                <field name="does_not_exist"/>
            </field>
            <xpath expr="//field[@name='move_ids']/tree/field[@name='product_id']" position="after">
                <field name="qty"/>
            </xpath>
            <xpath expr="//div[hasclass('o_td_label')]/span[1]" position="before">
                <span/>
            </xpath>
            <xpath expr="//page[@name='nonexistent_page']" position="inside"/>
            <button name="missing_btn" position="after"/>
            <field name="move_ids">
                <tree>
                    <field name="qty"/>
                </tree>
            </field>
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
    let report = verify_views(&graph, "my_mod").unwrap();

    assert!(!report.ok);
    assert!(report.xpaths_skipped_complex >= 1);

    let missing_fields: Vec<&str> = report
        .missing_fields
        .iter()
        .map(|f| f.target.as_str())
        .collect();
    assert_eq!(missing_fields, vec!["does_not_exist"]);

    let missing_xpaths: Vec<&str> = report
        .missing_xpath_targets
        .iter()
        .map(|f| f.target.as_str())
        .collect();
    assert_eq!(missing_xpaths.len(), 2, "got: {missing_xpaths:?}");
    assert!(missing_xpaths.contains(&"//page[@name='nonexistent_page']"));
    assert!(missing_xpaths.contains(&"<button @missing_btn>"));
}

#[test]
fn verify_views_follows_cross_model_inherit_id_ancestor_chain() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'version': '16.0.1.0.0', 'depends': []}",
    );
    write_file(
        &root.join("product/__manifest__.py"),
        "{'name': 'Product', 'version': '16.0.1.0.0', 'depends': ['base'], 'data': ['views/product_views.xml']}",
    );
    write_file(
        &root.join("product/models/product.py"),
        r#"
from odoo import fields, models

class ProductTemplate(models.Model):
    _name = "product.template"
    detailed_type = fields.Char()

class ProductProduct(models.Model):
    _name = "product.product"
    _inherits = {"product.template": "product_tmpl_id"}
    product_tmpl_id = fields.Many2one("product.template")
    default_code = fields.Char()
"#,
    );
    write_file(
        &root.join("product/views/product_views.xml"),
        r#"<odoo>
    <record id="product_template_form_view" model="ir.ui.view">
        <field name="name">product.template.common.form</field>
        <field name="model">product.template</field>
        <field name="arch" type="xml">
            <form>
                <field name="detailed_type"/>
                <div name="options"/>
            </form>
        </field>
    </record>
    <record id="product_normal_form_view" model="ir.ui.view">
        <field name="name">product.product.form</field>
        <field name="model">product.product</field>
        <field name="mode">primary</field>
        <field name="inherit_id" ref="product.product_template_form_view"/>
        <field name="arch" type="xml">
            <xpath expr="//field[@name='detailed_type']" position="after">
                <field name="default_code"/>
            </xpath>
        </field>
    </record>
</odoo>"#,
    );

    write_file(
        &root.join("ext_product/__manifest__.py"),
        "{'name': 'Ext Product', 'version': '16.0.1.0.0', 'depends': ['product'], 'data': ['views/ext.xml']}",
    );
    write_file(
        &root.join("ext_product/views/ext.xml"),
        r#"<odoo>
    <record id="product_product_ext" model="ir.ui.view">
        <field name="name">product.product.ext</field>
        <field name="model">product.product</field>
        <field name="inherit_id" ref="product.product_normal_form_view"/>
        <field name="arch" type="xml">
            <xpath expr="//field[@name='detailed_type']" position="attributes">
                <attribute name="readonly">0</attribute>
            </xpath>
            <xpath expr="//div[@name='options']" position="inside">
                <field name="default_code"/>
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
    let report = verify_views(&graph, "ext_product").unwrap();

    assert!(
        report.ok,
        "expected OK, got fields={:?} xpaths={:?}",
        report.missing_fields, report.missing_xpath_targets
    );
}
