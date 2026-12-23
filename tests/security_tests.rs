use odoo_inspect::graph::ModuleGraph;
use odoo_inspect::security_cmd::inspect_security;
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
fn aggregates_acls_global_and_group_record_rules_and_field_groups() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'depends': []}",
    );
    write_file(
        &root.join("sec_mod/__manifest__.py"),
        "{'name': 'Sec', 'depends': ['base'], 'data': ['security/ir.access.csv', 'security/rules.xml']}",
    );
    write_file(
        &root.join("sec_mod/models/doc.py"),
        r#"
from odoo import fields, models
class SecureDoc(models.Model):
    _name = "secure.doc"
    name = fields.Char()
    secret_note = fields.Text(groups="base.group_system")
"#,
    );
    write_file(
        &root.join("sec_mod/security/ir.access.csv"),
        "id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink\nacc_doc_user,doc user,model_secure_doc,base.group_user,1,1,0,0\n",
    );
    write_file(
        &root.join("sec_mod/security/rules.xml"),
        r#"<odoo>
    <record id="rule_doc_company" model="ir.rule">
        <field name="name">Doc multi-company</field>
        <field name="model_id" ref="model_secure_doc"/>
        <field name="domain_force">[('company_id', 'in', company_ids)]</field>
    </record>
    <record id="rule_doc_user" model="ir.rule">
        <field name="name">Doc own read/write</field>
        <field name="model_id" ref="sec_mod.model_secure_doc"/>
        <field name="groups" eval="[(4, ref('base.group_user'))]"/>
        <field name="perm_unlink" eval="False"/>
        <field name="domain_force">[('create_uid', '=', user.id)]</field>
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
    let report = inspect_security(&graph, "secure.doc", Some("sec_mod"), false).unwrap();

    assert_eq!(report.acl_rows.len(), 1);
    assert_eq!(report.acl_rows[0].permissions, "rw--");

    assert_eq!(report.record_rules.len(), 2);
    let global_rule = report
        .record_rules
        .iter()
        .find(|r| r.xmlid == "sec_mod.rule_doc_company")
        .unwrap();
    assert!(global_rule.global);
    assert_eq!(global_rule.permissions, "rwcu");

    let user_rule = report
        .record_rules
        .iter()
        .find(|r| r.xmlid == "sec_mod.rule_doc_user")
        .unwrap();
    assert!(!user_rule.global);
    assert_eq!(user_rule.groups, vec!["base.group_user"]);
    assert_eq!(user_rule.permissions, "rwc-");

    assert_eq!(report.field_groups.len(), 1);
    assert_eq!(report.field_groups[0].field, "secret_note");
}

#[test]
fn parses_odoo20_unified_ir_access_csv_with_operation_and_domain() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'depends': []}",
    );
    write_file(
        &root.join("v20_mod/__manifest__.py"),
        "{'name': 'V20', 'version': '20.0.1.0.0', 'depends': ['base'], 'data': ['security/ir.access.csv']}",
    );
    write_file(
        &root.join("v20_mod/models/approval.py"),
        "from odoo import models\nclass Approval(models.Model):\n    _name = 'agent.approval'\n",
    );
    write_file(
        &root.join("v20_mod/security/ir.access.csv"),
        concat!(
            "id,name,model_id,group_id/id,operation,domain\n",
            "acc_user,user,agent.approval,base.group_user,ru,\"[('company_id', 'in', company_ids)]\"\n",
            "acc_mgr,mgr,agent.approval,base.group_system,crud,\"[('company_id', 'in', company_ids)]\"\n",
        ),
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: root.to_path_buf(),
        config: None,
        addons_path: vec![root.to_path_buf()],
        odoo_src: None,
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);
    let report = inspect_security(&graph, "agent.approval", Some("v20_mod"), false).unwrap();

    assert_eq!(report.acl_rows.len(), 2);
    assert_eq!(report.acl_rows[0].permissions, "rw--");
    assert_eq!(
        report.acl_rows[0].domain.as_deref(),
        Some("[('company_id', 'in', company_ids)]")
    );
    assert_eq!(report.acl_rows[1].permissions, "rwcu");
}
