#![cfg(unix)]

use odoo_inspect::automations_cmd::{inspect_automations, AutomationsQuery};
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
fn inventories_crons_mail_templates_base_automations_and_wizards() {
    let tmp = tempdir().unwrap();
    let base = tmp.path();

    let odoo_src = base.join("odoo/custom/src/odoo");
    let core_addons = odoo_src.join("addons");
    let local_repo = base.join("odoo/custom/src/my_repo");
    let auto_addons = base.join("odoo/auto/addons");
    fs::create_dir_all(&auto_addons).unwrap();

    write_file(
        &odoo_src.join("odoo/release.py"),
        "version_info = (20, 0, 0, 'final', 0, '')\nseries = '20.0'\n",
    );
    write_file(
        &odoo_src.join("odoo/addons/base/__manifest__.py"),
        "{'name': 'Base', 'version': '20.0.1.0.0', 'depends': []}",
    );

    write_file(
        &core_addons.join("core_mod/__manifest__.py"),
        "{'name': 'Core', 'version': '20.0.1.0.0', 'depends': ['base'], 'data': ['data/cron.xml']}",
    );
    write_file(
        &core_addons.join("core_mod/data/cron.xml"),
        r#"<odoo>
    <record id="cron_core" model="ir.cron">
        <field name="name">Core Daily</field>
        <field name="model_id" ref="core_mod.model_demo_order"/>
        <field name="interval_number">1</field>
        <field name="interval_type">days</field>
        <field name="active" eval="False"/>
    </record>
</odoo>"#,
    );

    write_file(
        &local_repo.join("local_mod/__manifest__.py"),
        "{'name': 'Local', 'version': '20.0.1.0.0', 'depends': ['core_mod'], 'data': ['data/auto.xml']}",
    );
    write_file(
        &local_repo.join("local_mod/data/auto.xml"),
        r#"<odoo>
    <record id="cron_sync" model="ir.cron">
        <field name="name">Sync Orders</field>
        <field name="model_id" ref="core_mod.model_demo_order"/>
        <field name="interval_number">15</field>
        <field name="interval_type">minutes</field>
        <field name="code">model._cron_sync()</field>
    </record>
    <record id="mail_order_notify" model="mail.template">
        <field name="name">Order Notify</field>
        <field name="model_id" ref="core_mod.model_demo_order"/>
        <field name="subject">Order {{ object.name }}</field>
        <field name="email_to">ops@example.com</field>
    </record>
    <record id="auto_on_write" model="base.automation">
        <field name="name">Auto On Write</field>
        <field name="model_id" ref="core_mod.model_demo_order"/>
        <field name="trigger">on_write</field>
        <field name="state">code</field>
        <field name="filter_domain">[('state', '=', 'done')]</field>
    </record>
</odoo>"#,
    );
    write_file(
        &local_repo.join("local_mod/models/wizard.py"),
        r#"
from odoo import fields, models

class OrderWizard(models.TransientModel):
    _name = "demo.order.wizard"
    _description = "Order Wizard"
    order_id = fields.Many2one("demo.order")
"#,
    );

    symlink(core_addons.join("core_mod"), auto_addons.join("core_mod")).unwrap();
    symlink(local_repo.join("local_mod"), auto_addons.join("local_mod")).unwrap();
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

    let local = inspect_automations(
        &graph,
        &AutomationsQuery {
            model: Some("demo.order"),
            scope_module: None,
            only_local: true,
        },
    )
    .unwrap();
    assert_eq!(local.crons.len(), 1);
    assert_eq!(local.crons[0].xmlid, "local_mod.cron_sync");
    assert!(local.crons[0].active);
    assert!(local.crons[0].is_local);
    assert!(!local.crons[0].path.contains("auto/addons"));
    assert!(local.crons[0]
        .path
        .starts_with(local_repo_canon.to_str().unwrap()));

    assert_eq!(local.mail_templates.len(), 1);
    assert_eq!(local.mail_templates[0].xmlid, "local_mod.mail_order_notify");

    assert_eq!(local.base_automations.len(), 1);
    assert_eq!(
        local.base_automations[0].trigger.as_deref(),
        Some("on_write")
    );

    assert_eq!(local.wizards.len(), 1);
    assert_eq!(local.wizards[0].model, "demo.order.wizard");
    assert_eq!(
        local.wizards[0].description.as_deref(),
        Some("Order Wizard")
    );

    let full = inspect_automations(
        &graph,
        &AutomationsQuery {
            model: Some("demo.order"),
            scope_module: None,
            only_local: false,
        },
    )
    .unwrap();
    assert_eq!(full.crons.len(), 2);
    let core_cron = full
        .crons
        .iter()
        .find(|c| c.xmlid == "core_mod.cron_core")
        .unwrap();
    assert!(!core_cron.active);
    assert!(!core_cron.is_local);
}
