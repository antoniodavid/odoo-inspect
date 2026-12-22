# `odoo-inspect`

Fast, **100% static**, read-only Rust CLI for deterministic inspection of **Odoo 16–20** codebases — zero PostgreSQL, zero daemon, zero upfront context overhead for AI coding agents.

## Subcommands

| Subcommand | Purpose |
|---|---|
| `env` | Detect `odoo/release.py` series, local manifest versions, git branch, edition (`community` / `enterprise`), resolved `addons_path`, Doodba `/opt/odoo/` remaps, and **discrepancies**. |
| `deps <module>` | Transitive `depends` (topological load order), active reverse dependents, satisfied `auto_install` bridges, missing deps, and search-universe paths. |
| `model <model>` | `_name` / `_inherit` / `_inherits` chain ordered by module load order, fields, methods/decorators, constraints (`_sql_constraints` & `models.Constraint`), and ACL rows (`ir.model.access.csv` / `ir.access.csv`). |
| `xml <mod.xmlid>` | Full view/QWeb template inheritance tree (`<record model="ir.ui.view">`, `<template inherit_id>`, `<t t-call>`, `<xpath>` with exact `file:line`). |
| `verify-refs <module>` | Validate `ref`, `inherit_id`, `t-call`, `model`, and ACL CSV refs across XML and CSV; separates `missing_ref`, `undeclared_dependency`, and informational `dynamic_ref` (`exit 1` on errors). |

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
# Detect version, addons_path, Doodba remaps, and discrepancies
odoo-inspect --root /path/to/addon-or-repo --format text env

# Narrow module search universe (reduces 2,151 -> 83 modules on a typical O16 Doodba stack)
odoo-inspect --root /path/to/addon-or-repo --format text deps my_module

# Trace model inheritance chain & ACLs within a module's universe
odoo-inspect --root /path/to/addon-or-repo --format text model stock.move --module my_module

# Resolve full QWeb/view inheritance chain and xpaths
odoo-inspect --root /path/to/addon-or-repo --format text xml my_module.my_template

# Verify XML/CSV references and undeclared manifest dependencies (exit 1 on errors)
odoo-inspect --root /path/to/addon-or-repo verify-refs my_module
```

Optional overrides: `--config <odoo.conf>`, `--addons-path <dir>` (repeatable), `--odoo-src <dir>`.

## Measured Release Benchmarks (cold run, no cache)

Measured on local Doodba checkouts (Odoo 16: 2,151 active modules; Odoo 20: 708 active modules):

| Command | Odoo 16 | Odoo 20 |
|---|---|---|
| `env` | `45ms` | `25ms` |
| `deps` | `130ms` | `64ms` |
| `model` (scoped) | `359ms` | `91ms` |
| `xml` | `234ms` | — |
| `verify-refs` | — | `3331ms` |

Note: `verify-refs` parses all active modules across `addons_path` so it can distinguish `undeclared_dependency` (exists in another active module missing from `depends`) from `missing_ref`.

## Development & Tests

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

See [docs/spec.md](docs/spec.md) for architecture and slice status.

## License

MIT
