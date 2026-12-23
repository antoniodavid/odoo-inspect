#![cfg(unix)]

use odoo_inspect::config_cmd::{inspect_config, ConfigQuery};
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
fn inventories_xml_settings_and_python_config_parameters_and_redacts_secrets() {
    let tmp = tempdir().unwrap();
    let base = tmp.path();

    let odoo_src = base.join("odoo/custom/src/odoo");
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
        &local_repo.join("my_cfg/__manifest__.py"),
        "{'name': 'My Config', 'version': '20.0.1.0.0', 'depends': ['base'], 'data': ['data/params.xml']}",
    );
    write_file(
        &local_repo.join("my_cfg/data/params.xml"),
        r#"<odoo>
    <record id="p1" model="ir.config_parameter">
        <field name="key">my_cfg.endpoint</field>
        <field name="value">https://api.example.com</field>
    </record>
    <record id="p2" model="ir.config_parameter">
        <field name="key">my_cfg.api_token</field>
        <field name="value">super-secret-123</field>
    </record>
</odoo>"#,
    );
    write_file(
        &local_repo.join("my_cfg/models/settings.py"),
        r#"
from odoo import fields, models

class ResConfigSettings(models.TransientModel):
    _inherit = "res.config.settings"
    timeout = fields.Integer(config_parameter="my_cfg.timeout")
"#,
    );
    write_file(
        &local_repo.join("my_cfg/models/service.py"),
        r#"
class Service:
    def run(self):
        icp = self.env["ir.config_parameter"].sudo()
        url = icp.get_param("my_cfg.endpoint")
        icp.set_param("my_cfg.last_sync", "now")
        return url
"#,
    );

    symlink(local_repo.join("my_cfg"), auto_addons.join("my_cfg")).unwrap();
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

    let report = inspect_config(
        &graph,
        &ConfigQuery {
            scope_module: None,
            key_filter: None,
            only_local: true,
        },
    )
    .unwrap();

    assert_eq!(report.unique_keys_count, 4);
    assert_eq!(report.occurrences_count, 5);
    assert!(report.occurrences.iter().all(|o| o.is_local));
    assert!(report
        .occurrences
        .iter()
        .all(|o| !o.path.contains("auto/addons")
            && o.path.starts_with(local_repo_canon.to_str().unwrap())));

    let ep_xml = report
        .occurrences
        .iter()
        .find(|o| o.key == "my_cfg.endpoint" && o.kind == "xml_record")
        .unwrap();
    assert_eq!(ep_xml.detail.as_deref(), Some("https://api.example.com"));

    let tok_xml = report
        .occurrences
        .iter()
        .find(|o| o.key == "my_cfg.api_token" && o.kind == "xml_record")
        .unwrap();
    assert_eq!(tok_xml.detail.as_deref(), Some("<redacted>"));
    assert!(!serde_json::to_string(&report)
        .unwrap()
        .contains("super-secret-123"));

    assert!(report
        .occurrences
        .iter()
        .any(|o| o.key == "my_cfg.timeout" && o.kind == "settings_field"));
    assert!(report
        .occurrences
        .iter()
        .any(|o| o.key == "my_cfg.endpoint" && o.kind == "get_param"));
    assert!(report
        .occurrences
        .iter()
        .any(|o| o.key == "my_cfg.last_sync" && o.kind == "set_param"));

    let filtered = inspect_config(
        &graph,
        &ConfigQuery {
            scope_module: None,
            key_filter: Some("endpoint"),
            only_local: true,
        },
    )
    .unwrap();
    assert_eq!(filtered.occurrences_count, 2);
}
