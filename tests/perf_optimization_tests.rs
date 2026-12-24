use odoo_inspect::graph::ModuleGraph;
use odoo_inspect::py_parser::parse_python;
use odoo_inspect::verify_cmd::run_verify;
use odoo_inspect::verify_views_cmd::verify_views;
use odoo_inspect::workspace::{resolve_workspace, WorkspaceOptions};
use odoo_inspect::xml_index::verify_refs;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread;
use tempfile::TempDir;

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

#[test]
fn parse_python_reuses_thread_local_parser_across_calls_and_threads() {
    let sources = [
        "class A:\n    _name = 'x.a'\n",
        "class B:\n    _inherit = 'x.a'\n",
        "def foo(bar):\n    return bar + 1\n",
    ];
    for src in sources {
        let tree = parse_python(src).expect("should parse python");
        assert!(!tree.root_node().has_error());
    }

    let handles: Vec<_> = (0..4)
        .map(|i| {
            thread::spawn(move || {
                for j in 0..10 {
                    let src = format!("class M{i}_{j}:\n    _name = 'm.{i}.{j}'\n");
                    let tree = parse_python(&src).expect("thread parse failed");
                    assert!(!tree.root_node().has_error());
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
}

#[test]
fn run_verify_matches_standalone_refs_and_views_with_prototype_model() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let odoo_src = root.join("odoo");
    write_file(
        &odoo_src.join("odoo/release.py"),
        "version_info = (16, 0, 0, 'final', 0, '')\n",
    );
    write_file(
        &odoo_src.join("addons/base/__manifest__.py"),
        "{'name': 'Base', 'version': '16.0.1.0.0', 'depends': []}\n",
    );
    write_file(
        &odoo_src.join("addons/base/models/base.py"),
        "class BaseModel:\n    _name = 'res.partner'\n    name = fields.Char()\n",
    );

    let mod_dir = root.join("custom_mod");
    write_file(
        &mod_dir.join("__manifest__.py"),
        "{'name': 'Custom', 'version': '16.0.1.0.0', 'depends': ['base'], 'data': ['views/views.xml']}\n",
    );
    // Prototype model declaring BOTH _name and _inherit
    write_file(
        &mod_dir.join("models/custom.py"),
        "from odoo import fields, models\n\n\
class CustomItem(models.Model):\n    _name = 'custom.item'\n    _inherit = 'res.partner'\n    code = fields.Char()\n",
    );
    write_file(
        &mod_dir.join("views/views.xml"),
        "<odoo>\n\
  <record id='view_custom_form' model='ir.ui.view'>\n\
    <field name='name'>custom.item.form</field>\n\
    <field name='model'>custom.item</field>\n\
    <field name='arch' type='xml'>\n\
      <form><field name='name'/><field name='code'/><field name='missing_f'/></form>\n\
    </field>\n\
  </record>\n\
  <record id='act_partner' model='ir.actions.act_window'>\n\
    <field name='name'>Partners</field>\n\
    <field name='res_model'>res.partner</field>\n\
  </record>\n\
</odoo>\n",
    );

    let ws = resolve_workspace(&WorkspaceOptions {
        root: root.to_path_buf(),
        config: None,
        addons_path: vec![odoo_src.join("addons"), root.to_path_buf()],
        odoo_src: Some(odoo_src),
    })
    .unwrap();
    let graph = ModuleGraph::build(&ws);

    let combined = run_verify(&graph, "custom_mod", None).unwrap();
    let standalone_refs = verify_refs(&graph, "custom_mod").unwrap();
    let standalone_views = verify_views(&graph, "custom_mod").unwrap();

    assert_eq!(combined.refs.ok, standalone_refs.ok);
    assert_eq!(combined.refs.refs_checked, standalone_refs.refs_checked);
    assert_eq!(combined.refs.models_checked, standalone_refs.models_checked);
    assert_eq!(
        combined.refs.missing_refs.len(),
        standalone_refs.missing_refs.len()
    );
    assert_eq!(combined.views.ok, standalone_views.ok);
    assert_eq!(combined.views.views_checked, standalone_views.views_checked);
    assert_eq!(
        combined.views.fields_checked,
        standalone_views.fields_checked
    );
    assert_eq!(
        combined.views.missing_fields.len(),
        standalone_views.missing_fields.len()
    );
    assert!(!combined.views.ok);
    assert_eq!(combined.views.missing_fields.len(), 1);
    assert_eq!(combined.views.missing_fields[0].target, "missing_f");
}

#[test]
fn cli_jobs_flag_and_manifest_cache_hit_invalidation_and_corrupt_recovery() {
    let bin = env!("CARGO_BIN_EXE_odoo-inspect");
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("ws");
    let cache_dir = tmp.path().join("cache");
    let odoo_src = root.join("odoo");
    write_file(
        &odoo_src.join("odoo/release.py"),
        "version_info = (16, 0, 0, 'final', 0, '')\n",
    );
    write_file(
        &odoo_src.join("addons/base/__manifest__.py"),
        "{'name': 'Base', 'version': '16.0.1.0.0', 'depends': []}\n",
    );
    let mod_manifest = root.join("my_mod/__manifest__.py");
    write_file(
        &mod_manifest,
        "{'name': 'My Mod', 'version': '16.0.1.0.0', 'depends': ['base']}\n",
    );

    // 1. Cold run with --jobs 2 creates cache file
    let out1 = Command::new(bin)
        .env("ODOO_INSPECT_CACHE_DIR", &cache_dir)
        .args([
            "--root",
            root.to_str().unwrap(),
            "--odoo-src",
            odoo_src.to_str().unwrap(),
            "--addons-path",
            odoo_src.join("addons").to_str().unwrap(),
            "--addons-path",
            root.to_str().unwrap(),
            "-j",
            "2",
            "deps",
            "my_mod",
        ])
        .output()
        .unwrap();
    assert!(
        out1.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let json1: serde_json::Value = serde_json::from_slice(&out1.stdout).unwrap();
    assert_eq!(json1["version"], "16.0.1.0.0");

    let cache_file = cache_dir.join("manifests-v1.json");
    assert!(
        cache_file.is_file(),
        "manifest cache file should be created"
    );

    // 2. Warm run returns identical output
    let out2 = Command::new(bin)
        .env("ODOO_INSPECT_CACHE_DIR", &cache_dir)
        .args([
            "--root",
            root.to_str().unwrap(),
            "--odoo-src",
            odoo_src.to_str().unwrap(),
            "--addons-path",
            odoo_src.join("addons").to_str().unwrap(),
            "--addons-path",
            root.to_str().unwrap(),
            "--jobs",
            "2",
            "deps",
            "my_mod",
        ])
        .output()
        .unwrap();
    assert!(out2.status.success());
    let json2: serde_json::Value = serde_json::from_slice(&out2.stdout).unwrap();
    assert_eq!(json2["version"], "16.0.1.0.0");

    // 3. Changing manifest (different len + mtime) invalidates cache entry
    thread::sleep(std::time::Duration::from_millis(20));
    write_file(
        &mod_manifest,
        "{'name': 'My Mod Updated', 'version': '16.0.2.0.0', 'depends': ['base']}\n",
    );
    let out3 = Command::new(bin)
        .env("ODOO_INSPECT_CACHE_DIR", &cache_dir)
        .args([
            "--root",
            root.to_str().unwrap(),
            "--odoo-src",
            odoo_src.to_str().unwrap(),
            "--addons-path",
            odoo_src.join("addons").to_str().unwrap(),
            "--addons-path",
            root.to_str().unwrap(),
            "deps",
            "my_mod",
        ])
        .output()
        .unwrap();
    assert!(out3.status.success());
    let json3: serde_json::Value = serde_json::from_slice(&out3.stdout).unwrap();
    assert_eq!(json3["version"], "16.0.2.0.0");

    // 4. Corrupt JSON cache fails open and recovers cleanly
    fs::write(&cache_file, b"{corrupt json").unwrap();
    let out4 = Command::new(bin)
        .env("ODOO_INSPECT_CACHE_DIR", &cache_dir)
        .args([
            "--root",
            root.to_str().unwrap(),
            "--odoo-src",
            odoo_src.to_str().unwrap(),
            "--addons-path",
            odoo_src.join("addons").to_str().unwrap(),
            "--addons-path",
            root.to_str().unwrap(),
            "deps",
            "my_mod",
        ])
        .output()
        .unwrap();
    assert!(out4.status.success());
    let json4: serde_json::Value = serde_json::from_slice(&out4.stdout).unwrap();
    assert_eq!(json4["version"], "16.0.2.0.0");
}
