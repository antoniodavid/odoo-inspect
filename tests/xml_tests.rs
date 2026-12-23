use odoo_inspect::graph::ModuleGraph;
use odoo_inspect::workspace::{resolve_workspace, WorkspaceOptions};
use odoo_inspect::xml_index::{inspect_model_views, inspect_xml_chain, verify_refs};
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
fn resolves_qweb_template_inheritance_and_t_call_chain() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'depends': []}",
    );
    write_file(
        &root.join("mod_root/__manifest__.py"),
        "{'name': 'Root', 'depends': ['base'], 'data': ['views/tpl.xml']}",
    );
    write_file(
        &root.join("mod_root/views/tpl.xml"),
        r#"<odoo>
    <template id="helper_tpl"><span/></template>
    <template id="base_report"><t t-call="mod_root.helper_tpl"/></template>
</odoo>"#,
    );
    write_file(
        &root.join("mod_mid/__manifest__.py"),
        "{'name': 'Mid', 'depends': ['mod_root'], 'data': ['views/tpl.xml']}",
    );
    write_file(
        &root.join("mod_mid/views/tpl.xml"),
        r#"<odoo>
    <template id="mid_report" inherit_id="mod_root.base_report" priority="20">
        <xpath expr="//span" position="after"><div/></xpath>
    </template>
</odoo>"#,
    );
    write_file(
        &root.join("mod_leaf/__manifest__.py"),
        "{'name': 'Leaf', 'depends': ['mod_mid'], 'data': ['views/tpl.xml']}",
    );
    write_file(
        &root.join("mod_leaf/views/tpl.xml"),
        r#"<odoo>
    <template id="leaf_report" inherit_id="mod_mid.mid_report">
        <xpath expr="//div" position="replace"><p/></xpath>
    </template>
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
    let report = inspect_xml_chain(&graph, "mod_mid.mid_report", None).unwrap();

    assert!(report.found);
    assert_eq!(report.ancestors.len(), 1);
    assert_eq!(report.ancestors[0].xmlid, "mod_root.base_report");
    assert_eq!(report.descendants.len(), 1);
    assert_eq!(report.descendants[0].xmlid, "mod_leaf.leaf_report");
    assert_eq!(report.descendants[0].xpaths[0].position, "replace");

    let helper = inspect_xml_chain(&graph, "mod_root.helper_tpl", None).unwrap();
    assert_eq!(helper.t_calls_in, vec!["mod_root.base_report"]);
}

#[test]
fn verify_refs_distinguishes_missing_undeclared_and_dynamic_refs() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'depends': []}",
    );
    write_file(
        &root.join("base/models/partner.py"),
        "from odoo import models\nclass Partner(models.Model):\n    _name = 'res.partner'\n",
    );
    write_file(
        &root.join("other_mod/__manifest__.py"),
        "{'name': 'Other', 'depends': ['base'], 'data': ['views/other.xml']}",
    );
    write_file(
        &root.join("other_mod/views/other.xml"),
        "<odoo><template id=\"other_tpl\"><div/></template></odoo>",
    );
    write_file(
        &root.join("my_mod/__manifest__.py"),
        "{'name': 'My Mod', 'depends': ['base'], 'data': ['security/ir.access.csv', 'views/my.xml']}",
    );
    write_file(
        &root.join("my_mod/security/ir.access.csv"),
        "id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink\nacc_ok,ok,model_res_partner,,1,0,0,0\n",
    );
    write_file(
        &root.join("my_mod/views/my.xml"),
        r#"<odoo>
    <template id="my_tpl">
        <t t-call="other_mod.other_tpl"/>
        <t t-call="missing_mod.nope"/>
        <t t-call="{{ dynamic_tpl }}"/>
    </template>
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
    let report = verify_refs(&graph, "my_mod").unwrap();

    assert!(!report.ok);
    assert!(report.phase2_scanned);
    assert_eq!(report.missing_refs.len(), 1);
    assert_eq!(report.missing_refs[0].ref_value, "missing_mod.nope");
    assert_eq!(report.undeclared_dependencies.len(), 1);
    assert_eq!(
        report.undeclared_dependencies[0].ref_value,
        "other_mod.other_tpl"
    );
    assert_eq!(report.dynamic_refs.len(), 1);
}

#[test]
fn verify_refs_skips_phase2_when_all_refs_resolve_in_depends_closure() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'depends': []}",
    );
    write_file(
        &root.join("base/models/partner.py"),
        "from odoo import models\nclass Partner(models.Model):\n    _name = 'res.partner'\n",
    );
    write_file(
        &root.join("unrelated/__manifest__.py"),
        "{'name': 'Unrelated', 'depends': ['base'], 'data': ['views/bad.xml']}",
    );
    write_file(
        &root.join("unrelated/views/bad.xml"),
        "<odoo><not-closed></odoo>",
    );
    write_file(
        &root.join("clean_mod/__manifest__.py"),
        "{'name': 'Clean', 'depends': ['base'], 'data': ['views/ok.xml']}",
    );
    write_file(
        &root.join("clean_mod/views/ok.xml"),
        "<odoo><template id=\"ok_tpl\"><div/></template><template id=\"ok_call\"><t t-call=\"clean_mod.ok_tpl\"/></template></odoo>",
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: root.to_path_buf(),
        config: None,
        addons_path: vec![root.to_path_buf()],
        odoo_src: None,
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);
    let report = verify_refs(&graph, "clean_mod").unwrap();

    assert!(report.ok);
    assert!(!report.phase2_scanned);
    assert_eq!(report.modules_scanned, 2);
}

#[test]
fn groups_model_views_by_type_with_multilevel_extensions() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    write_file(
        &root.join("base/__manifest__.py"),
        "{'name': 'Base', 'depends': []}",
    );
    write_file(
        &root.join("m_base/__manifest__.py"),
        "{'name': 'M Base', 'depends': ['base'], 'data': ['views/v.xml']}",
    );
    write_file(
        &root.join("m_base/views/v.xml"),
        r#"<odoo>
    <record id="item_form" model="ir.ui.view">
        <field name="name">item.form</field>
        <field name="model">demo.item</field>
        <field name="arch" type="xml"><form><field name="name"/></form></field>
    </record>
    <record id="item_list" model="ir.ui.view">
        <field name="name">item.list</field>
        <field name="model">demo.item</field>
        <field name="arch" type="xml"><list><field name="name"/></list></field>
    </record>
</odoo>"#,
    );
    write_file(
        &root.join("m_ext1/__manifest__.py"),
        "{'name': 'M Ext1', 'depends': ['m_base'], 'data': ['views/v.xml']}",
    );
    write_file(
        &root.join("m_ext1/views/v.xml"),
        r#"<odoo>
    <record id="item_form_ext1" model="ir.ui.view">
        <field name="name">item.form.ext1</field>
        <field name="model">demo.item</field>
        <field name="inherit_id" ref="m_base.item_form"/>
        <field name="arch" type="xml"><xpath expr="//field[@name='name']" position="after"><field name="x"/></xpath></field>
    </record>
</odoo>"#,
    );
    write_file(
        &root.join("m_ext2/__manifest__.py"),
        "{'name': 'M Ext2', 'depends': ['m_ext1'], 'data': ['views/v.xml']}",
    );
    write_file(
        &root.join("m_ext2/views/v.xml"),
        r#"<odoo>
    <record id="item_form_ext2" model="ir.ui.view">
        <field name="name">item.form.ext2</field>
        <field name="model">demo.item</field>
        <field name="inherit_id" ref="m_ext1.item_form_ext1"/>
        <field name="arch" type="xml"><xpath expr="//field[@name='x']" position="after"><field name="y"/></xpath></field>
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
    let report = inspect_model_views(&graph, "demo.item", Some("m_base"), false).unwrap();

    assert_eq!(report.base_views_count, 2);
    assert_eq!(report.by_type["form"].len(), 1);
    assert_eq!(report.by_type["list"].len(), 1);
    assert_eq!(
        report.by_type["form"][0].extensions[0].xmlid,
        "m_ext1.item_form_ext1"
    );
    assert_eq!(
        report.by_type["form"][0].extensions[0].children[0].xmlid,
        "m_ext2.item_form_ext2"
    );
    assert!(report.orphan_extensions.is_empty());
}
