# `odoo-inspect`

Fast, **100% static**, read-only Rust CLI for deterministic inspection of **Odoo 16–20** codebases — zero PostgreSQL, zero daemon, zero upfront context overhead for AI coding agents.

## Subcommands (v0.4.0)

| Subcommand | Purpose |
|---|---|
| `env` | Detect `odoo/release.py` series, local manifest versions, git branch, edition (`community` / `enterprise`), resolved `addons_path`, Doodba `/opt/odoo/` remaps, and named **discrepancies**. |
| `deps <module>` | Transitive `depends` (topological load order), active reverse dependents, satisfied `auto_install` bridges, missing deps, and search-universe paths (`is_local`). |
| `model <model>` | `_name` / `_inherit` / `_inherits` chain ordered by module load order, fields, methods/decorators, constraints (`_sql_constraints` & `models.Constraint`), and ACL rows. Supports `--only-local`. |
| `field <model.field>` | Field overrides in load order, reactive methods (same-model and cross-model `<rel>.<field>`), and XML/QWeb view usages. Supports `--only-local`. |
| `method <model.method>` | Topological override chain with signature, decorators, canonical `path:line`, and `super()` chain-break detection (preserved across full chain with `--only-local`). |
| `views <model>` | All base views grouped by type (`form`, `list`/`tree`, `kanban`, `search`, …) with full recursive inheritance trees and `<xpath>`. Supports `--only-local` (prunes siblings, keeps parent chains). |
| `security <model>` | Unified ACLs (`ir.model.access.csv` + Odoo 20 `ir.access.csv` `operation`/`domain`), `ir.rule` record rules (global vs group), and field `groups=`. Supports `--only-local`. |
| `actions <model>` | UI entrypoint bridge: `menuitem` breadcrumbs → `ir.actions.act_window` / `report` / `server` / `client` (with domain, context, QWeb report template, OWL tag). Supports `--only-local`. |
| `owl` | Asset bundles (`manifest['assets']` directives), OWL `Component` + `static template` linkage, `registry.category(...).add(...)`, `patch(...)`, and client QWeb (`t-name` / `t-inherit`). Supports `--bundle`, `--symbol`, `--only-local`. |
| `routes` | HTTP/JSON-RPC controller inventory (`@http.route` paths, `type`, `auth`, `methods`, `csrf`, `readonly`), security flags (`public_auth`, `csrf_disabled`), and cross-addon route collisions. Supports `--path`, `--only-local`. |
| `automations` | Inventory `ir.cron`, `mail.template`, `base.automation`, and `TransientModel` wizards (with related models). Supports `--model`, `--only-local`. |
| `check-compat <module>` | Deterministic Odoo 16–20 breaking-change/deprecation audit (`attrs`/`states`, `<tree>`, `view_mode`, `owl="1"`, `_sql_constraints`, `groups_id`, legacy `ir.model.access.csv`, OWL 3 `useState`/`bus_service`/`static props`) + `migrations/` inventory (`exit 1` on errors). |
| `config` | Inventory `ir.config_parameter` XML records (redacting secret values), `res.config.settings` `config_parameter="..."` fields, and `get_param`/`set_param` calls. Supports `--key`, `--only-local`. |
| `xml <mod.xmlid>` | Full view/QWeb template inheritance tree (`<record model="ir.ui.view">`, `<template inherit_id>`, `<t t-call>`, `<xpath>` with exact canonical `path:line`). |
| `verify-refs <module>` | **2-phase** reference & undeclared-dependency validator across XML (incl. `groups=`/`t-groups=`/`<attribute name="groups">`, `!`/`-` negation) and CSV (`exit 1` on errors). |
| `verify-views <module>` | Static `<field name="...">` (incl. mixins, `_inherits`, inline subviews) and simple `<xpath>`/`position=` target validator across `depends` closure + cross-model ancestor views (`exit 1` on errors). |

## Install

```bash
cargo build --release
mkdir -p "$HOME/.local/bin"
cp target/release/odoo-inspect "$HOME/.local/bin/odoo-inspect"
odoo-inspect --version
```

## Usage

Output is compact JSON by default (ideal for agents, with canonical resolved `path`, backward-compatible relative `file`, and `is_local`). Pass `--format text` for human-readable output, and run directly from inside a Doodba addon repo (auto-detects `odoo.conf` and `release.py`).

```bash
odoo-inspect --format text env
odoo-inspect --format text deps my_module
odoo-inspect --format text model stock.move --only-local
odoo-inspect --format text field stock.move.owner_id --only-local
odoo-inspect --format text method stock.move._action_done --only-local
odoo-inspect --format text views stock.picking --only-local
odoo-inspect --format text security agent.approval --only-local
odoo-inspect --format text actions stock.picking --only-local
odoo-inspect --format text owl --only-local
odoo-inspect --format text routes --only-local
odoo-inspect --format text automations --only-local
odoo-inspect --format text check-compat my_module --target 20.0
odoo-inspect --format text config --only-local
odoo-inspect --format text xml my_module.my_template
odoo-inspect verify-refs my_module
odoo-inspect verify-views my_module
```

Optional overrides: `--root <path>`, `--config <odoo.conf>`, `--addons-path <dir>` (repeatable), `--odoo-src <dir>`.

## Measured Release Benchmarks (v0.2.0, cold run, no cache)

Measured on local Doodba checkouts (Odoo 16: 2,151 active modules; Odoo 20: 708 active modules):

| Command | Odoo 16 | Odoo 20 |
|---|---|---|
| `env` | `41ms` | `23ms` |
| `deps` | `121ms` | `46ms` |
| `model` (scoped) | `295ms` | `76ms` |
| `field` (scoped) | `300ms` | — |
| `method` (scoped) | — | `70ms` |
| `views` (scoped) | `197ms` | — |
| `security` (scoped) | — | `85ms` |
| `xml` | `205ms` | — |
| `verify-refs` (2-phase) | — | `427ms` *(was `3331ms` in v0.1.0)* |

## Development & Tests

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

See [docs/spec.md](docs/spec.md) for architecture and slice status.

## License

MIT
