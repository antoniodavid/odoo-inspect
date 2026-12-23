#![cfg(unix)]

use odoo_inspect::graph::ModuleGraph;
use odoo_inspect::owl_cmd::{inspect_owl, OwlQuery};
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
fn inspects_asset_bundles_owl_components_registries_patches_and_templates() {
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
        &core_addons.join("web/__manifest__.py"),
        r#"{
    'name': 'Web',
    'version': '20.0.1.0.0',
    'depends': ['base'],
    'assets': {
        'web.assets_backend': [
            'web/static/src/core/list.js',
        ],
    },
}"#,
    );
    write_file(
        &core_addons.join("web/static/src/core/list.xml"),
        "<templates><t t-name=\"web.ListView\"><div/></t></templates>",
    );

    write_file(
        &local_repo.join("my_ui/__manifest__.py"),
        r#"{
    'name': 'My UI',
    'version': '20.0.1.0.0',
    'depends': ['web'],
    'assets': {
        'web.assets_backend': [
            'my_ui/static/src/**/*',
            ('before', 'web/static/src/core/list.js', 'my_ui/static/src/patch.js'),
        ],
        'web.assets_tests': [
            'my_ui/static/tests/**/*',
        ],
    },
}"#,
    );
    write_file(
        &local_repo.join("my_ui/static/src/board/board.js"),
        r#"
import { Component } from "@odoo/owl";
import { registry } from "@web/core/registry";

export class GoalBoard extends Component {
    static template = "my_ui.GoalBoard";
    setup() {}
}

registry
    .category("actions")
    .add("my_ui_board", GoalBoard);
"#,
    );
    write_file(
        &local_repo.join("my_ui/static/src/patch.js"),
        r#"
import { patch } from "@web/core/utils/patch";
patch(ListController.prototype, {
    setup() {},
});
"#,
    );
    write_file(
        &local_repo.join("my_ui/static/src/board/board.xml"),
        r#"<templates xml:space="preserve">
    <t t-name="my_ui.GoalBoard"><div class="o_goal_board"/></t>
    <t t-inherit="web.ListView" t-inherit-mode="extension"/>
</templates>"#,
    );

    symlink(core_addons.join("web"), auto_addons.join("web")).unwrap();
    symlink(local_repo.join("my_ui"), auto_addons.join("my_ui")).unwrap();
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

    let report = inspect_owl(
        &graph,
        &OwlQuery {
            scope_module: None,
            bundle: None,
            symbol: None,
            only_local: true,
        },
    )
    .unwrap();

    assert!(report.only_local);
    let backend_assets: Vec<_> = report
        .asset_entries
        .iter()
        .filter(|a| a.bundle == "web.assets_backend")
        .collect();
    assert_eq!(backend_assets.len(), 2);
    assert!(backend_assets
        .iter()
        .any(|a| a.directive == "append" && a.spec == "my_ui/static/src/**/*"));
    assert!(backend_assets.iter().any(|a| {
        a.directive == "before"
            && a.target.as_deref() == Some("web/static/src/core/list.js")
            && a.spec == "my_ui/static/src/patch.js"
    }));

    assert_eq!(report.components.len(), 1);
    let comp = &report.components[0];
    assert_eq!(comp.name, "GoalBoard");
    assert_eq!(comp.template.as_deref(), Some("my_ui.GoalBoard"));
    assert!(comp.is_local);
    assert!(comp.path.starts_with(local_repo_canon.to_str().unwrap()));
    assert!(comp
        .template_path
        .as_deref()
        .is_some_and(|p| p.ends_with("my_ui/static/src/board/board.xml")));

    assert_eq!(report.registries.len(), 1);
    assert_eq!(report.registries[0].category, "actions");
    assert_eq!(report.registries[0].key, "my_ui_board");

    assert_eq!(report.patches.len(), 1);
    assert_eq!(report.patches[0].target, "ListController.prototype");

    assert_eq!(report.templates.len(), 2);
    assert!(report
        .templates
        .iter()
        .any(|t| t.t_name.as_deref() == Some("my_ui.GoalBoard")));
    assert!(report
        .templates
        .iter()
        .any(|t| t.t_inherit.as_deref() == Some("web.ListView")
            && t.t_inherit_mode.as_deref() == Some("extension")));

    // Filter by bundle
    let by_bundle = inspect_owl(
        &graph,
        &OwlQuery {
            scope_module: None,
            bundle: Some("web.assets_backend"),
            symbol: None,
            only_local: true,
        },
    )
    .unwrap();
    assert_eq!(by_bundle.asset_entries.len(), 2);

    // Filter by symbol
    let by_symbol = inspect_owl(
        &graph,
        &OwlQuery {
            scope_module: None,
            bundle: None,
            symbol: Some("GoalBoard"),
            only_local: true,
        },
    )
    .unwrap();
    assert_eq!(by_symbol.components.len(), 1);
    assert_eq!(by_symbol.patches.len(), 0);
}
