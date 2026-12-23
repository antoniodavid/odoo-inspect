# Changelog

All notable changes to `odoo-inspect` are documented here.

## [0.6.0] - 2026-12-23

- Changed default CLI output format to single-line `--format json-compact` (matching `docs/spec.md`); keep `--format json` for pretty-printed JSON.
- Omitted `null` fields and empty arrays/maps from JSON outputs (`skip_serializing_if`) across all report structs, cutting `model` and `verify-*` payloads by ~28–40%.
- Omitted redundant `search_universe` from `deps` CLI output by default (preserving `search_universe_count`); pass `--with-universe` to include it.
- Defaulted `owl`, `routes`, `automations`, and `config` to local scope when `--root` contains local addons (with a fast local-only scan for `owl`/`automations`/`config`, while `routes` keeps external collision detection); pass `--all` for the full workspace.
- Added `--summary` and `--section fields,methods,constraints,acls` filters to `model` (reporting omitted member counts).
- Grouped repeated `check-compat` / `verify` findings by `(severity, rule, min_series, path, file, message)` with `lines: [...]` in JSON and `[Nx]` in text, while keeping per-line results in `--format sarif` for GitHub Code Scanning.
- Filtered `installable: False` modules out of the active `ModuleGraph` (tracked in `non_installable_modules`).

## [0.5.0] - 2026-12-23

- Added `verify <module> [--target <series>]` meta-command running `verify-refs`, `verify-views`, and optional `check-compat` in one CI gate (`exit 1` on errors).
- Added `--format json-compact` (single-line JSON for lower agent token overhead) and `--format sarif` (SARIF 2.1.0 for GitHub Code Scanning).
- Added `odools.toml` auto-discovery fallback and read-only `init-odools` config generator.
- Optimized `--only-local` `field` scans (restricted to transitive dependency closure of local modules; 2,181 -> 146 modules on a large Odoo 16 checkout).
- Added cross-platform `#[cfg(unix)]` guards for symlink tests, real-binary CLI E2E tests, `CONTRIBUTING.md`, GitHub Actions CI, and multi-platform release workflows.

## [0.4.0] - 2026-12-23

- Added `automations` (`ir.cron`, `mail.template`, `base.automation`, `TransientModel` wizards).
- Added `check-compat <module> --target <series>` (deterministic Odoo 16–20 checks + `migrations/` inventory).
- Added `config` (`ir.config_parameter` XML with secret redaction, `res.config.settings`, `get_param`/`set_param`).

## [0.3.0] - 2026-12-23

- Added `actions <model>` (`menuitem` breadcrumbs -> `act_window`/`report`/`server`/`client` actions).
- Added `verify-views <module>` (static `<field>` + simple `<xpath>`/`position=` validator with cross-model ancestor chains).
- Added `owl` (`manifest['assets']` directives, OWL components + `template_path`, registries, `patch()`, client QWeb).
- Added `routes` (`@http.route` inventory, security flags, cross-addon collision detection).

## [0.2.2] - 2026-12-23

- Validated `groups=`, `t-groups=`, and `<attribute name="groups">` in `verify-refs` (supporting `!` and `-` negation).
- Added cross-model reactive decorator detection (`<rel_field>.<field>`) to `field`.

## [0.2.1] - 2026-12-22

- Added `--only-local` filtering and `is_local` tagging across `model`, `field`, `method`, `views`, and `security`.
- Added canonical symlink-resolved `path` alongside backward-compatible relative `file`.
- Named offending local addons and versions in `env` discrepancies.

## [0.2.0] - 2026-12-21

- Added `field`, `method`, `views`, and `security` (including Odoo 20 unified `ir.access.csv`).
- Added 2-phase `verify-refs` optimization.

## [0.1.0] - 2026-12-21

- Initial release: workspace resolution cascade (flags, `odoo.conf` with Doodba `/opt/odoo/` remaps, `addons.yaml`), `env`, `deps`, `model`, `xml`, and `verify-refs`.
