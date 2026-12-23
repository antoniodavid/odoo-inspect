#![cfg(unix)]

use odoo_inspect::actions_cmd::inspect_actions;
use odoo_inspect::graph::ModuleGraph;
use odoo_inspect::workspace::{resolve_workspace, WorkspaceOptions};
use std::fs;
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
fn maps_act_windows_reports_server_actions_and_menu_breadcrumbs() {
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
        "{'name': 'Stock', 'version': '16.0.1.0.0', 'depends': ['base'], 'data': ['views/stock_views.xml']}",
    );
    write_file(
        &core_addons.join("stock/views/stock_views.xml"),
        r#"<odoo>
    <menuitem id="menu_root" name="Inventory"/>
    <menuitem id="menu_ops" name="Operations" parent="menu_root"/>
    <record id="action_picking" model="ir.actions.act_window">
        <field name="name">Transfers</field>
        <field name="res_model">stock.picking</field>
        <field name="view_mode">tree,form</field>
        <field name="domain">[('state', '!=', 'cancel')]</field>
        <field name="context">{'default_picking_type': 'outgoing'}</field>
    </record>
    <menuitem id="menu_picking" name="Transfers" parent="menu_ops" action="action_picking" sequence="10"/>
</odoo>"#,
    );

    write_file(
        &local_repo.join("custom_mod/__manifest__.py"),
        "{'name': 'Custom', 'version': '16.0.1.0.0', 'depends': ['stock'], 'data': ['views/custom_actions.xml']}",
    );
    write_file(
        &local_repo.join("custom_mod/views/custom_actions.xml"),
        r#"<odoo>
    <record id="report_delivery" model="ir.actions.report">
        <field name="name">Delivery Slip</field>
        <field name="model">stock.picking</field>
        <field name="report_type">qweb-pdf</field>
        <field name="report_name">custom_mod.tmpl_delivery</field>
        <field name="binding_model_id" ref="stock.model_stock_picking"/>
    </record>
    <record id="srv_reset" model="ir.actions.server">
        <field name="name">Reset Transfers</field>
        <field name="model_id" ref="stock.model_stock_picking"/>
        <field name="state">code</field>
        <field name="code">records.action_reset()</field>
    </record>
    <menuitem id="menu_custom_picking" name="Custom Transfers" parent="stock.menu_ops" action="stock.action_picking" groups="base.group_user"/>
</odoo>"#,
    );

    symlink(core_addons.join("stock"), auto_addons.join("stock")).unwrap();
    symlink(
        local_repo.join("custom_mod"),
        auto_addons.join("custom_mod"),
    )
    .unwrap();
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
    let local_repo_canon = fs::canonicalize(&local_repo).unwrap();

    let full = inspect_actions(&graph, "stock.picking", None, false).unwrap();
    assert_eq!(full.act_windows.len(), 1);
    assert_eq!(full.act_windows[0].xmlid, "stock.action_picking");
    assert_eq!(full.act_windows[0].view_mode.as_deref(), Some("tree,form"));
    assert_eq!(full.reports.len(), 1);
    assert_eq!(
        full.reports[0].report_name.as_deref(),
        Some("custom_mod.tmpl_delivery")
    );
    assert_eq!(full.server_actions.len(), 1);
    assert_eq!(full.server_actions[0].xmlid, "custom_mod.srv_reset");
    assert_eq!(full.menus.len(), 2);

    let core_menu = full
        .menus
        .iter()
        .find(|m| m.xmlid == "stock.menu_picking")
        .unwrap();
    assert_eq!(
        core_menu.breadcrumb,
        vec!["Inventory", "Operations", "Transfers"]
    );
    let local_menu = full
        .menus
        .iter()
        .find(|m| m.xmlid == "custom_mod.menu_custom_picking")
        .unwrap();
    assert_eq!(
        local_menu.breadcrumb,
        vec!["Inventory", "Operations", "Custom Transfers"]
    );
    assert!(local_menu.is_local);
    assert!(!local_menu.path.contains("auto/addons"));
    assert!(local_menu
        .path
        .starts_with(local_repo_canon.to_str().unwrap()));

    let local = inspect_actions(&graph, "stock.picking", None, true).unwrap();
    assert!(local.only_local);
    assert_eq!(local.reports.len(), 1);
    assert_eq!(local.server_actions.len(), 1);
    assert_eq!(local.menus.len(), 1);
    assert_eq!(local.menus[0].xmlid, "custom_mod.menu_custom_picking");
    // stock.action_picking is kept because local menu references it
    assert_eq!(local.act_windows.len(), 1);
    assert_eq!(local.act_windows[0].xmlid, "stock.action_picking");
}
