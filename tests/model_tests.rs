use odoo_inspect::graph::ModuleGraph;
use odoo_inspect::model_cmd::{inspect_model, ModelQuery};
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
fn traces_inheritance_chain_fields_constraints_and_acls_across_v16_and_v20() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'depends': []}",
    );
    write_file(
        &root.join("core_mod/__manifest__.py"),
        "{'name': 'Core', 'version': '20.0.1.0.0', 'depends': ['base']}",
    );
    write_file(
        &root.join("core_mod/models/item.py"),
        r#"
from odoo import api, fields, models

class DemoItem(models.Model):
    _name = "demo.item"
    _description = "Demo Item"

    name = fields.Char(required=True)
    partner_id = fields.Many2one("res.partner", check_company=True)
    total = fields.Float(compute="_compute_total", store=True)

    _sql_constraints = [("name_uniq", "unique(name)", "Name must be unique")]
    _code_uniq = models.Constraint("unique(code)", "Code must be unique")

    @api.depends("name")
    def _compute_total(self):
        for rec in self:
            rec.total = 0.0
"#,
    );
    write_file(
        &root.join("core_mod/security/ir.access.csv"),
        "id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink\naccess_demo_item_user,demo.item.user,model_demo_item,base.group_user,1,1,1,0\n",
    );

    write_file(
        &root.join("ext_mod/__manifest__.py"),
        "{'name': 'Ext', 'version': '20.0.1.0.0', 'depends': ['core_mod']}",
    );
    write_file(
        &root.join("ext_mod/models/item.py"),
        r#"
from odoo import fields, models

class DemoItemExt(models.Model):
    _inherit = ["mail.thread", "demo.item"]

    extra = fields.Char()

    def action_do(self):
        return True
"#,
    );
    write_file(
        &root.join("ext_mod/security/ir.model.access.csv"),
        "id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink\naccess_demo_item_mgr,demo.item.mgr,core_mod.model_demo_item,base.group_system,1,1,1,1\n",
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: root.to_path_buf(),
        config: None,
        addons_path: vec![root.to_path_buf()],
        odoo_src: None,
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);
    let report = inspect_model(
        &graph,
        &ModelQuery {
            model: "demo.item",
            scope_module: Some("core_mod"),
            limit: 50,
            include_tests: false,
            only_local: false,
        },
    )
    .unwrap();

    assert_eq!(report.contributions.len(), 2);
    assert_eq!(report.contributions[0].module, "core_mod");
    assert_eq!(report.contributions[0].kind, "definition");
    assert_eq!(report.contributions[1].module, "ext_mod");
    assert_eq!(report.contributions[1].kind, "extension");

    let c0 = &report.contributions[0];
    assert_eq!(c0.constraints.len(), 2);
    let total_field = c0.fields.iter().find(|f| f.name == "total").unwrap();
    assert_eq!(total_field.compute.as_deref(), Some("_compute_total"));
    assert_eq!(total_field.store, Some(true));
    let partner_field = c0.fields.iter().find(|f| f.name == "partner_id").unwrap();
    assert_eq!(partner_field.comodel_name.as_deref(), Some("res.partner"));
    assert_eq!(partner_field.check_company, Some(true));

    assert_eq!(report.acl_rows.len(), 2);
    assert_eq!(report.acl_rows[0].permissions, "rwc-");
    assert_eq!(report.acl_rows[1].permissions, "rwcu");
}
