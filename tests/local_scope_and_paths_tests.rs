#![cfg(unix)]

use odoo_inspect::env_cmd::build_env_report;
use odoo_inspect::graph::ModuleGraph;
use odoo_inspect::model_cmd::{inspect_model, ModelQuery};
use odoo_inspect::security_cmd::inspect_security;
use odoo_inspect::symbol_cmd::{inspect_field, inspect_method};
use odoo_inspect::workspace::{resolve_workspace, WorkspaceOptions};
use odoo_inspect::xml_index::{inspect_model_views, inspect_xml_chain, verify_refs};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

struct Fixture {
    _tmp: tempfile::TempDir,
    local_repo: PathBuf,
    core_addons: PathBuf,
    ext_repo: PathBuf,
}

fn build_doodba_fixture() -> Fixture {
    let tmp = tempdir().unwrap();
    let base = tmp.path();

    let odoo_src = base.join("odoo/custom/src/odoo");
    let core_addons = odoo_src.join("addons");
    let ext_repo = base.join("odoo/custom/src/oca");
    let local_repo = base.join("odoo/custom/src/my_repo");
    let auto_addons = base.join("odoo/auto/addons");
    fs::create_dir_all(&auto_addons).unwrap();

    // Odoo core release.py
    write_file(
        &odoo_src.join("odoo/release.py"),
        "version_info = (16, 0, 0, 'final', 0, '')\nseries = '16.0'\n",
    );

    // Minimal core base addon in odoo/odoo/addons
    write_file(
        &odoo_src.join("odoo/addons/base/__manifest__.py"),
        "{'name': 'Base', 'version': '16.0.1.0.0', 'depends': []}",
    );
    write_file(
        &odoo_src.join("odoo/addons/base/models/ir_model.py"),
        "from odoo import models\nclass IrRule(models.Model):\n    _name = 'ir.rule'\n",
    );

    // Core stock addon (external relative to local_repo)
    write_file(
        &core_addons.join("stock/__manifest__.py"),
        "{'name': 'Stock', 'version': '16.0.1.0.0', 'depends': ['base'], 'data': ['views/stock_views.xml', 'security/ir.model.access.csv', 'security/stock_rules.xml']}",
    );
    write_file(
        &core_addons.join("stock/models/stock_move.py"),
        r#"
from odoo import api, fields, models

class StockMove(models.Model):
    _name = "stock.move"
    owner_id = fields.Many2one("res.partner", groups="base.group_user")

    def _action_done(self, cancel_backorder=False):
        return True
"#,
    );
    write_file(
        &core_addons.join("stock/models/stock_picking.py"),
        "from odoo import models\nclass StockPicking(models.Model):\n    _name = 'stock.picking'\n",
    );
    write_file(
        &core_addons.join("stock/views/stock_views.xml"),
        r#"<odoo>
    <record id="view_picking_form" model="ir.ui.view">
        <field name="name">stock.picking.form</field>
        <field name="model">stock.picking</field>
        <field name="arch" type="xml"><form><field name="name"/></form></field>
    </record>
    <record id="view_picking_tree" model="ir.ui.view">
        <field name="name">stock.picking.tree</field>
        <field name="model">stock.picking</field>
        <field name="arch" type="xml"><tree><field name="name"/></tree></field>
    </record>
    <record id="view_move_form" model="ir.ui.view">
        <field name="name">stock.move.form</field>
        <field name="model">stock.move</field>
        <field name="arch" type="xml"><form><field name="owner_id"/></form></field>
    </record>
</odoo>"#,
    );
    write_file(
        &core_addons.join("stock/security/ir.model.access.csv"),
        "id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink\nacc_move_core,move core,model_stock_move,base.group_user,1,0,0,0\n",
    );
    write_file(
        &core_addons.join("stock/security/stock_rules.xml"),
        r#"<odoo>
    <record id="rule_move_core" model="ir.rule">
        <field name="name">Move core rule</field>
        <field name="model_id" ref="model_stock_move"/>
        <field name="domain_force">[(1, '=', 1)]</field>
    </record>
</odoo>"#,
    );

    // External OCA addons
    write_file(
        &ext_repo.join("oca_other/__manifest__.py"),
        "{'name': 'OCA Other', 'version': '16.0.1.0.0', 'depends': ['stock'], 'data': ['views/picking_views.xml']}",
    );
    write_file(
        &ext_repo.join("oca_other/views/picking_views.xml"),
        r#"<odoo>
    <record id="view_form_other" model="ir.ui.view">
        <field name="name">stock.picking.form.other</field>
        <field name="model">stock.picking</field>
        <field name="inherit_id" ref="stock.view_picking_form"/>
        <field name="arch" type="xml"><xpath expr="//form" position="inside"><field name="origin"/></xpath></field>
    </record>
    <record id="view_tree_other" model="ir.ui.view">
        <field name="name">stock.picking.tree.other</field>
        <field name="model">stock.picking</field>
        <field name="inherit_id" ref="stock.view_picking_tree"/>
        <field name="arch" type="xml"><xpath expr="//tree" position="inside"><field name="origin"/></xpath></field>
    </record>
</odoo>"#,
    );

    write_file(
        &ext_repo.join("oca_mid/__manifest__.py"),
        "{'name': 'OCA Mid', 'version': '16.0.1.0.0', 'depends': ['stock'], 'data': ['views/picking_views.xml']}",
    );
    write_file(
        &ext_repo.join("oca_mid/views/picking_views.xml"),
        r#"<odoo>
    <record id="view_form_mid" model="ir.ui.view">
        <field name="name">stock.picking.form.mid</field>
        <field name="model">stock.picking</field>
        <field name="inherit_id" ref="stock.view_picking_form"/>
        <field name="arch" type="xml"><xpath expr="//form" position="inside"><field name="partner_id"/></xpath></field>
    </record>
</odoo>"#,
    );

    // Local addons inside local_repo
    write_file(
        &local_repo.join("custom_stock/__manifest__.py"),
        "{'name': 'Custom Stock', 'version': '16.0.1.0.0', 'depends': ['stock', 'oca_mid'], 'data': ['views/custom_views.xml', 'security/ir.model.access.csv', 'security/custom_rules.xml']}",
    );
    write_file(
        &local_repo.join("custom_stock/models/stock_move.py"),
        r#"
from odoo import api, fields, models

class StockMove(models.Model):
    _inherit = "stock.move"
    owner_id = fields.Many2one("res.partner", tracking=True, groups="base.group_system")

    @api.depends("owner_id")
    def _compute_owner_flag(self):
        pass

    def _action_done(self, cancel_backorder=False):
        return True
"#,
    );
    write_file(
        &local_repo.join("custom_stock/views/custom_views.xml"),
        r#"<odoo>
    <record id="view_form_local" model="ir.ui.view">
        <field name="name">stock.picking.form.local</field>
        <field name="model">stock.picking</field>
        <field name="inherit_id" ref="oca_mid.view_form_mid"/>
        <field name="arch" type="xml"><xpath expr="//form" position="inside"><field name="note"/></xpath></field>
    </record>
    <record id="view_move_form_local" model="ir.ui.view">
        <field name="name">stock.move.form.local</field>
        <field name="inherit_id" ref="stock.view_move_form"/>
        <field name="arch" type="xml"><field name="owner_id" position="attributes"><attribute name="required">1</attribute></field></field>
    </record>
    <record id="view_broken_ref" model="ir.ui.view">
        <field name="name">broken</field>
        <field name="inherit_id" ref="stock.nonexistent_view"/>
        <field name="arch" type="xml"><form/></field>
    </record>
</odoo>"#,
    );
    write_file(
        &local_repo.join("custom_stock/security/ir.model.access.csv"),
        "id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink\nacc_move_local,move local,stock.model_stock_move,base.group_system,1,1,1,1\n",
    );
    write_file(
        &local_repo.join("custom_stock/security/custom_rules.xml"),
        r#"<odoo>
    <record id="rule_move_local" model="ir.rule">
        <field name="name">Move local rule</field>
        <field name="model_id" ref="stock.model_stock_move"/>
        <field name="domain_force">[('company_id', 'in', company_ids)]</field>
    </record>
</odoo>"#,
    );

    // Local addons for env discrepancy test
    write_file(
        &local_repo.join("legacy_mod/__manifest__.py"),
        "{'name': 'Legacy', 'version': '1.14.1', 'depends': ['base']}",
    );
    write_file(
        &local_repo.join("ok_mod/__manifest__.py"),
        "{'name': 'OK', 'version': '16.0.1.0.0', 'depends': ['base']}",
    );

    // Symlink everything into auto/addons to simulate Doodba
    symlink(core_addons.join("stock"), auto_addons.join("stock")).unwrap();
    symlink(ext_repo.join("oca_other"), auto_addons.join("oca_other")).unwrap();
    symlink(ext_repo.join("oca_mid"), auto_addons.join("oca_mid")).unwrap();
    symlink(
        local_repo.join("custom_stock"),
        auto_addons.join("custom_stock"),
    )
    .unwrap();
    symlink(
        local_repo.join("legacy_mod"),
        auto_addons.join("legacy_mod"),
    )
    .unwrap();
    symlink(local_repo.join("ok_mod"), auto_addons.join("ok_mod")).unwrap();

    // Doodba odoo.conf pointing to auto/addons
    write_file(
        &base.join("odoo/auto/odoo.conf"),
        &format!("[options]\naddons_path = {}\n", auto_addons.display()),
    );

    Fixture {
        _tmp: tmp,
        local_repo,
        core_addons,
        ext_repo,
    }
}

#[test]
fn env_discrepancy_names_offending_local_addons() {
    let fx = build_doodba_fixture();
    let ws = resolve_workspace(&WorkspaceOptions {
        root: fx.local_repo.clone(),
        config: None,
        addons_path: vec![],
        odoo_src: None,
    })
    .unwrap();
    let report = build_env_report(&ws);

    assert!(!report.discrepancies.is_empty());
    let disc = report
        .discrepancies
        .iter()
        .find(|d| d.kind == "release_vs_manifest")
        .unwrap();
    assert!(
        disc.message.contains("legacy_mod"),
        "expected offender name in message, got: {}",
        disc.message
    );
    assert!(
        disc.message.contains("1.14.1"),
        "expected offender version in message, got: {}",
        disc.message
    );
    assert!(
        !disc.message.contains("ok_mod"),
        "should not list matching addon ok_mod in message, got: {}",
        disc.message
    );
}

#[test]
fn canonical_paths_resolve_symlinks_and_tag_is_local() {
    let fx = build_doodba_fixture();
    let ws = resolve_workspace(&WorkspaceOptions {
        root: fx.local_repo.clone(),
        config: None,
        addons_path: vec![],
        odoo_src: None,
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);

    let core_stock_canon = fs::canonicalize(&fx.core_addons).unwrap();
    let local_repo_canon = fs::canonicalize(&fx.local_repo).unwrap();
    let ext_repo_canon = fs::canonicalize(&fx.ext_repo).unwrap();

    // model
    let model = inspect_model(
        &graph,
        &ModelQuery {
            model: "stock.move",
            scope_module: None,
            limit: 50,
            include_tests: false,
            only_local: false,
        },
    )
    .unwrap();
    let core_c = model
        .contributions
        .iter()
        .find(|c| c.module == "stock")
        .unwrap();
    let local_c = model
        .contributions
        .iter()
        .find(|c| c.module == "custom_stock")
        .unwrap();
    assert!(!core_c.is_local);
    assert!(local_c.is_local);
    assert!(!core_c.path.contains("auto/addons"));
    assert!(core_c.path.starts_with(core_stock_canon.to_str().unwrap()));
    assert_eq!(core_c.file, "models/stock_move.py");
    assert!(!local_c.path.contains("auto/addons"));
    assert!(local_c.path.starts_with(local_repo_canon.to_str().unwrap()));
    assert_eq!(local_c.file, "models/stock_move.py");

    // field
    let field = inspect_field(&graph, "stock.move.owner_id", None, false).unwrap();
    let core_d = field
        .definitions
        .iter()
        .find(|d| d.module == "stock")
        .unwrap();
    let local_d = field
        .definitions
        .iter()
        .find(|d| d.module == "custom_stock")
        .unwrap();
    assert!(!core_d.is_local);
    assert!(local_d.is_local);
    assert!(core_d.path.starts_with(core_stock_canon.to_str().unwrap()));
    assert!(local_d.path.starts_with(local_repo_canon.to_str().unwrap()));

    // method
    let method = inspect_method(&graph, "stock.move._action_done", None, false).unwrap();
    assert_eq!(method.overrides.len(), 2);
    assert!(!method.overrides[0].is_local);
    assert!(method.overrides[1].is_local);
    assert!(!method.overrides[0].path.contains("auto/addons"));
    assert!(method.overrides[1]
        .path
        .starts_with(local_repo_canon.to_str().unwrap()));

    // views
    let views = inspect_model_views(&graph, "stock.picking", None, false).unwrap();
    let form_base = &views.by_type["form"][0];
    assert!(!form_base.is_local);
    assert!(form_base
        .path
        .starts_with(core_stock_canon.to_str().unwrap()));
    let mid = form_base
        .extensions
        .iter()
        .find(|e| e.xmlid == "oca_mid.view_form_mid")
        .unwrap();
    assert!(!mid.is_local);
    assert!(mid.path.starts_with(ext_repo_canon.to_str().unwrap()));
    assert!(mid.children[0].is_local);
    assert!(mid.children[0]
        .path
        .starts_with(local_repo_canon.to_str().unwrap()));

    // security
    let sec = inspect_security(&graph, "stock.move", None, false).unwrap();
    let core_acl = sec.acl_rows.iter().find(|a| a.module == "stock").unwrap();
    let local_acl = sec
        .acl_rows
        .iter()
        .find(|a| a.module == "custom_stock")
        .unwrap();
    assert!(!core_acl.is_local);
    assert!(local_acl.is_local);
    assert!(!local_acl.path.contains("auto/addons"));
    assert!(local_acl
        .path
        .starts_with(local_repo_canon.to_str().unwrap()));

    // xml
    let xml = inspect_xml_chain(&graph, "oca_mid.view_form_mid", None).unwrap();
    let tgt = xml.target.unwrap();
    assert!(!tgt.is_local);
    assert!(tgt.path.starts_with(ext_repo_canon.to_str().unwrap()));
    assert!(xml.descendants[0].is_local);
    assert!(xml.descendants[0]
        .path
        .starts_with(local_repo_canon.to_str().unwrap()));

    // verify-refs
    let vr = verify_refs(&graph, "custom_stock").unwrap();
    assert!(!vr.ok);
    let broken = vr
        .missing_refs
        .iter()
        .find(|f| f.ref_value == "stock.nonexistent_view")
        .expect("expected stock.nonexistent_view in missing_refs");
    assert!(!broken.path.contains("auto/addons"));
    assert!(broken.path.starts_with(local_repo_canon.to_str().unwrap()));
    assert_eq!(broken.file, "views/custom_views.xml");
}

#[test]
fn method_only_local_preserves_super_chain_break_detection() {
    let fx = build_doodba_fixture();
    let ws = resolve_workspace(&WorkspaceOptions {
        root: fx.local_repo.clone(),
        config: None,
        addons_path: vec![],
        odoo_src: None,
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);

    let report = inspect_method(&graph, "stock.move._action_done", None, true).unwrap();
    assert!(report.only_local);
    assert_eq!(report.total_overrides_count, 2);
    assert_eq!(report.overrides_count, 1);
    assert_eq!(report.overrides.len(), 1);
    assert_eq!(report.overrides[0].module, "custom_stock");
    assert!(report.overrides[0].is_local);
    assert!(report.overrides[0].breaks_super_chain);
    assert_eq!(report.breaks_super_count, 1);
}

#[test]
fn views_only_local_prunes_unrelated_siblings_and_preserves_parent_chain() {
    let fx = build_doodba_fixture();
    let ws = resolve_workspace(&WorkspaceOptions {
        root: fx.local_repo.clone(),
        config: None,
        addons_path: vec![],
        odoo_src: None,
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);

    let report = inspect_model_views(&graph, "stock.picking", None, true).unwrap();
    assert!(report.only_local);
    assert!(report.by_type.contains_key("form"));
    assert!(
        !report.by_type.contains_key("tree"),
        "tree has no local views and must be pruned"
    );
    assert_eq!(report.base_views_count, 1);

    let form_views = &report.by_type["form"];
    assert_eq!(form_views.len(), 1);
    assert_eq!(form_views[0].xmlid, "stock.view_picking_form");
    assert!(!form_views[0].is_local);

    assert_eq!(form_views[0].extensions.len(), 1);
    assert_eq!(form_views[0].extensions[0].xmlid, "oca_mid.view_form_mid");
    assert!(!form_views[0].extensions[0].is_local);

    assert_eq!(form_views[0].extensions[0].children.len(), 1);
    assert_eq!(
        form_views[0].extensions[0].children[0].xmlid,
        "custom_stock.view_form_local"
    );
    assert!(form_views[0].extensions[0].children[0].is_local);
}

#[test]
fn field_and_security_and_model_only_local_filter_cleanly() {
    let fx = build_doodba_fixture();
    let ws = resolve_workspace(&WorkspaceOptions {
        root: fx.local_repo.clone(),
        config: None,
        addons_path: vec![],
        odoo_src: None,
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);

    // field
    let field = inspect_field(&graph, "stock.move.owner_id", None, true).unwrap();
    assert!(field.only_local);
    assert_eq!(field.definitions.len(), 1);
    assert!(field.definitions[0].is_local);
    assert_eq!(field.definitions[0].module, "custom_stock");
    assert_eq!(field.reactive_methods.len(), 1);
    assert!(field.reactive_methods[0].is_local);
    assert_eq!(field.view_usages.len(), 1);
    assert!(field.view_usages[0].is_local);
    assert_eq!(
        field.view_usages[0].xmlid,
        "custom_stock.view_move_form_local"
    );

    // security
    let sec = inspect_security(&graph, "stock.move", None, true).unwrap();
    assert!(sec.only_local);
    assert_eq!(sec.acl_rows.len(), 1);
    assert!(sec.acl_rows[0].is_local);
    assert_eq!(sec.record_rules.len(), 1);
    assert!(sec.record_rules[0].is_local);
    assert_eq!(sec.field_groups.len(), 1);
    assert!(sec.field_groups[0].is_local);

    // model
    let model = inspect_model(
        &graph,
        &ModelQuery {
            model: "stock.move",
            scope_module: None,
            limit: 50,
            include_tests: false,
            only_local: true,
        },
    )
    .unwrap();
    assert!(model.only_local);
    assert_eq!(model.contributions_count, 1);
    assert_eq!(model.contributions.len(), 1);
    assert!(model.contributions[0].is_local);
    assert_eq!(model.acl_rows.len(), 1);
    assert!(model.acl_rows[0].is_local);
}
