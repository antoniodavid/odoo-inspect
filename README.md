# `odoo-inspect`

Fast, **100% static**, read-only Rust CLI for deterministic inspection of **Odoo 16–20** codebases — zero PostgreSQL, zero daemon, zero upfront context overhead for AI coding agents.

## Subcommands (v0.2.0)

| Subcommand | Purpose |
|---|---|
| `env` | Detect `odoo/release.py` series, local manifest versions, git branch, edition (`community` / `enterprise`), resolved `addons_path`, Doodba `/opt/odoo/` remaps, and **discrepancies**. |
| `deps <module>` | Transitive `depends` (topological load order), active reverse dependents, satisfied `auto_install` bridges, missing deps, and search-universe paths. |
| `model <model>` | `_name` / `_inherit` / `_inherits` chain ordered by module load order, fields, methods/decorators, constraints (`_sql_constraints` & `models.Constraint`), and ACL rows. |
| `field <model.field>` | Field overrides in load order, reactive methods (`compute`/`inverse`/`search`, `@api.depends`/`constrains`/`onchange`), and XML/QWeb view usages. |
| `method <model.method>` | Topological override chain with signature, decorators, `file:line`, and `super()` chain-break detection. |
| `views <model>` | All base views grouped by type (`form`, `list`/`tree`, `kanban`, `search`, …) with full recursive inheritance trees and `<xpath>`. |
| `security <model>` | Unified ACLs (`ir.model.access.csv` + Odoo 20 `ir.access.csv` `operation`/`domain`), `ir.rule` record rules (global vs group), and field `groups=`. |
| `xml <mod.xmlid>` | Full view/QWeb template inheritance tree (`<record model="ir.ui.view">`, `<template inherit_id>`, `<t t-call>`, `<xpath>` with exact `file:line`). |
| `verify-refs <module>` | **2-phase** reference & undeclared-dependency validator across XML and CSV (`exit 1` on errors; skips full scan when everything resolves in `depends`). |

## Install

```bash
cargo build --release
mkdir -p "$HOME/.local/bin"
cp target/release/odoo-inspect "$HOME/.local/bin/odoo-inspect"
odoo-inspect --version
```

## Usage

Output is compact JSON by default (ideal for agents). Pass `--format text` for human-readable output.

```bash
odoo-inspect --root /path/to/repo --format text env
odoo-inspect --root /path/to/repo --format text deps my_module
odoo-inspect --root /path/to/repo --format text model stock.move --module my_module
odoo-inspect --root /path/to/repo --format text field stock.move.subtotal --module my_module
odoo-inspect --root /path/to/repo --format text method agent.approval.write --module agent_approval
odoo-inspect --root /path/to/repo --format text views stock.picking --module my_module
odoo-inspect --root /path/to/repo --format text security agent.approval --module agent_approval
odoo-inspect --root /path/to/repo --format text xml my_module.my_template
odoo-inspect --root /path/to/repo verify-refs my_module
```

Optional overrides: `--config <odoo.conf>`, `--addons-path <dir>` (repeatable), `--odoo-src <dir>`.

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
