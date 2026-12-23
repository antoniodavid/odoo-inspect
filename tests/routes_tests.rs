#![cfg(unix)]

use odoo_inspect::graph::ModuleGraph;
use odoo_inspect::routes_cmd::{inspect_routes, RoutesQuery};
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
fn extracts_http_routes_security_flags_and_detects_overrides() {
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
        &core_addons.join("base_api/__manifest__.py"),
        "{'name': 'Base API', 'version': '20.0.1.0.0', 'depends': ['base']}",
    );
    write_file(
        &core_addons.join("base_api/controllers/main.py"),
        r#"
from odoo import http

class BaseApiController(http.Controller):
    @http.route('/api/v1/health', type='http', auth='public', methods=['GET'], csrf=False)
    def health(self):
        return 'ok'

    @http.route(['/api/v1/items', '/api/v1/items/<int:item_id>'], type='json', auth='user', methods=['POST'])
    def items(self, item_id=None):
        return {}
"#,
    );

    write_file(
        &local_repo.join("custom_api/__manifest__.py"),
        "{'name': 'Custom API', 'version': '20.0.1.0.0', 'depends': ['base_api']}",
    );
    write_file(
        &local_repo.join("custom_api/controllers/main.py"),
        r#"
from odoo import http

class CustomApiController(http.Controller):
    @http.route('/api/v1/health', type='http', auth='user', methods=['GET'])
    def health(self):
        return 'custom ok'

    @http.route('/api/v1/local', type='jsonrpc', auth='none', csrf=False, readonly=True)
    def local_endpoint(self):
        return {'status': 'ok'}
"#,
    );

    symlink(core_addons.join("base_api"), auto_addons.join("base_api")).unwrap();
    symlink(
        local_repo.join("custom_api"),
        auto_addons.join("custom_api"),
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

    let full = inspect_routes(
        &graph,
        &RoutesQuery {
            scope_module: None,
            path_prefix: None,
            only_local: false,
        },
    )
    .unwrap();
    assert_eq!(full.routes_count, 4);
    assert_eq!(full.collisions_count, 1);
    assert_eq!(full.collisions[0].route, "/api/v1/health");
    assert_eq!(full.collisions[0].handlers.len(), 2);

    let base_health = full
        .routes
        .iter()
        .find(|r| r.module == "base_api" && r.routes == vec!["/api/v1/health"])
        .unwrap();
    assert!(base_health
        .security_flags
        .contains(&"public_auth".to_string()));
    assert!(base_health
        .security_flags
        .contains(&"csrf_disabled".to_string()));

    let local_only = inspect_routes(
        &graph,
        &RoutesQuery {
            scope_module: None,
            path_prefix: None,
            only_local: true,
        },
    )
    .unwrap();
    assert!(local_only.only_local);
    assert_eq!(local_only.routes_count, 2);
    assert!(local_only.routes.iter().all(|r| r.is_local));
    assert!(local_only
        .routes
        .iter()
        .all(|r| r.path.starts_with(local_repo_canon.to_str().unwrap())));
    // Collision with base_api on /api/v1/health MUST still be reported
    assert_eq!(local_only.collisions_count, 1);
    assert_eq!(local_only.collisions[0].route, "/api/v1/health");

    let local_ep = local_only
        .routes
        .iter()
        .find(|r| r.routes == vec!["/api/v1/local"])
        .unwrap();
    assert_eq!(local_ep.route_type, "jsonrpc");
    assert_eq!(local_ep.auth, "none");
    assert_eq!(local_ep.csrf, Some(false));
    assert_eq!(local_ep.readonly, Some(true));
    assert!(local_ep.security_flags.contains(&"public_auth".to_string()));
    assert!(local_ep
        .security_flags
        .contains(&"csrf_disabled".to_string()));

    let filtered = inspect_routes(
        &graph,
        &RoutesQuery {
            scope_module: None,
            path_prefix: Some("/api/v1/local"),
            only_local: true,
        },
    )
    .unwrap();
    assert_eq!(filtered.routes_count, 1);
    assert_eq!(filtered.routes[0].method_name, "local_endpoint");
}
