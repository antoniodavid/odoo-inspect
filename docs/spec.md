# `odoo-inspect` v0.2 — Spec

Fast, **100% static**, read-only Rust CLI that answers deterministic structural questions about Odoo 16–20 codebases in a single invocation — zero PostgreSQL, zero daemon, zero MCP server overhead.

## Design Principles

- **CLI-first for coding agents**: zero upfront context-window schema cost; works natively in OpenCode, Antigravity, Claude Code, Codex, CI, and terminals.
- **Library/CLI separation**: `src/lib.rs` holds pure deterministic analysis functions; `src/cli.rs` is a thin presentation wrapper.
- **Static & read-only**: reads only files on disk (never opens DB connections or modifies source files).
- **Checkout-first & cross-version (Odoo 16–20)**: handles both legacy layouts (`odoo/models.py`, `_sql_constraints`, `ir.model.access.csv`, `<tree>`) and Odoo 20 layouts (`odoo/orm/`, `models.Constraint`, unified `ir.access.csv` with `model_id`/`operation`/`domain`, `<list>`).
- **Compact JSON default**: structured JSON output by default (bounded for agent contexts) plus `--format text` for human reading.

## `addons_path` Resolution Cascade

1. Explicit flags (`--addons-path`, `--odoo-src`, `--config <odoo.conf>`).
2. `odoo.conf` or `odoo/auto/odoo.conf` found at `--root` or walking up parent directories (max 6 levels). Container paths like `/opt/odoo/...` inside a Doodba workspace are automatically remapped to `<doodba_root>/odoo/...` and reported in `env`.
3. Doodba layout: `<doodba_root>/odoo/auto/addons` and/or `<doodba_root>/odoo/custom/src/addons.yaml` (commented entries ignored) plus core `<doodba_root>/odoo/custom/src/odoo/{addons,odoo/addons}`.
4. Generic fallback: `--root` and its immediate subdirectories containing `__manifest__.py` (emitting a warning if no core `odoo/release.py` is located).

## Subcommands (v0.6.0 — 18 Commands)

All report items include canonical resolved `path` (following Doodba `auto/addons` symlinks), backward-compatible relative `file`, and `is_local` relative to `--root`. Default format is single-line `json-compact` omitting `null` fields and empty lists; `installable: False` modules are excluded from the active `ModuleGraph`. `owl`, `routes`, `automations`, and `config` default to local scope when `--root` has local addons (pass `--all` for full workspace). `model` supports `--summary` and `--section fields,methods,constraints,acls`. `deps` omits `search_universe` unless `--with-universe` is passed. `check-compat` groups repeated findings in text/JSON (`lines: [...]`) while keeping per-line results in SARIF.

| Subcommand | Output |
|---|---|
| `env` | Detected `release.py` series, local addon manifest versions (sample up to 50), git branch, edition (`community` / `enterprise`), resolved `addons_path`, remappings, and named **discrepancies**. |
| `deps <module>` | Transitive `depends` in topological load order, active reverse dependents, satisfied `auto_install` bridges, missing deps, and host paths (`is_local`). |
| `model <model>` | Inheritance chain (`_name` / `_inherit` / `_inherits`) ordered by module load order, fields, methods, decorators, constraints, and ACL rows (`ir.model.access.csv` / `ir.access.csv`). Supports `--only-local`. |
| `field <model.field>` | Field base definition & overrides in load order, reactive methods (`compute`/`inverse`/`search` + `@api.depends`/`constrains`/`onchange`), and view/QWeb usages. Supports `--only-local`. |
| `method <model.method>` | Topological method override chain with signature, decorators, canonical `path:line`, and `super()` chain-break detection (computed over the full chain even with `--only-local`). |
| `views <model>` | Base views grouped by type (`form`, `list`/`tree`, `kanban`, `search`, etc.) with full recursive extension trees, `priority`, and `<xpath>`. `--only-local` prunes unrelated siblings while preserving required parent chains. |
| `security <model>` | Unified view of ACLs (`ir.model.access.csv` + Odoo 20 `ir.access.csv` `operation`/`domain`), `ir.rule` record rules (global vs group), and field `groups=`. Supports `--only-local`. |
| `xml <mod.xmlid>` | Ancestor chain + descendant tree (ordered by module load order & `priority`) across `<record model="ir.ui.view">`, QWeb `<template inherit_id>`, and `<t t-call>`, with `<xpath>` and canonical `path:line`. |
| `verify-refs <module>` | **2-phase** validation (fast path over `depends` closure; lazy fallback over all active modules only when unresolved items exist) separating `missing_ref`, `undeclared_dependency`, and `dynamic_ref`. Exits `1` on errors. |

## Slices

### v0.1
- [x] Slice 1 — Repo, spec, `addons_path` resolver & `env`
- [x] Slice 2 — `tree-sitter-python` `__manifest__.py` parser & `deps`
- [x] Slice 3 — Parallel Python AST (`rayon`) & `model`
- [x] Slice 4 — XML/QWeb (`roxmltree`) & `xml` + `verify-refs`
- [x] Slice 5 — Release binary polish, docs & optional ODF v2 integration

### v0.2
- [x] Slice 6 — `field <model.field>` (overrides, reactive decorators & view usages)
- [x] Slice 7 — `method <model.method>` (topological override chain & `super()` analysis)
- [x] Slice 8 — `views <model>` (views grouped by type + full inheritance trees)
- [x] Slice 9 — `security <model>` (ACLs + Odoo 20 `ir.access.csv` + `ir.rule` + field `groups=`)
- [x] Slice 10 — 2-phase `verify-refs` optimization, release `0.2.0` & ODF v2 sync
- [x] Slice 11 — `v0.2.1`: `--only-local` filtering, `is_local` tagging, canonical symlink-resolved `path`, and named `env` discrepancies
- [x] Slice 12 — `v0.2.2`: XML view/QWeb `groups=` validation in `verify-refs` and cross-model reactive decorators in `field`

### v0.3
- [x] Slice 13 — `actions <model>` (menus with breadcrumbs, `act_window`/`report`/`server`/`client` actions)
- [x] Slice 14 — `verify-views <module>` (static field & simple xpath validation with cross-model ancestor chains)
- [x] Slice 15 — `owl` (`manifest['assets']`, OWL components, registries, `patch()`, client QWeb templates)
- [x] Slice 16 — `routes` (`@http.route` inventory, security flags, route collision detection) & release `0.3.0`

### v0.4
- [x] Slice 18 — `automations` (`ir.cron`, `mail.template`, `base.automation`, `TransientModel` wizards)
- [x] Slice 19 — `check-compat <module> --target <series>` (deterministic Odoo 16–20 rules + `migrations/` inventory)
- [x] Slice 20 — `config` (`ir.config_parameter` inventory with secret redaction) & release `0.4.0`

### v0.5
- [x] Slice 22 — `verify <module>` meta-command, `--format json-compact`, and `--format sarif` (SARIF 2.1.0)
- [x] Slice 23 — `odools.toml` discovery, `init-odools`, and fast `--only-local` `field` scan
### v0.6
- [x] Slice 25 — `v0.6.0`: `json-compact` default, `skip_serializing_if` for `null`/empty lists, `deps` omits `search_universe` by default (`--with-universe`), local-by-default inventory (`owl`, `routes`, `automations`, `config`) + `--all`, `model --summary`/`--section`, grouped `check-compat` findings (per-line SARIF), and `installable: False` filtering
