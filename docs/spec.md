# `odoo-inspect` v0.1 — Spec

Fast, **100% static**, read-only Rust CLI that answers deterministic structural questions about Odoo 16–20 codebases in a single invocation — zero PostgreSQL, zero daemon, zero MCP server overhead.

## Design Principles

- **CLI-first for coding agents**: zero upfront context-window schema cost; works natively in OpenCode, Antigravity, Claude Code, Codex, CI, and terminals.
- **Library/CLI separation**: `src/lib.rs` holds pure deterministic analysis functions; `src/cli.rs` is a thin presentation wrapper so another interface can be added later only if real usage justifies it.
- **Static & read-only**: reads only files on disk (never opens DB connections or modifies source files).
- **Checkout-first & cross-version (Odoo 16–20)**: handles both legacy layouts (`odoo/models.py`, `_sql_constraints`, `ir.model.access.csv`, `<tree>`) and Odoo 20 layouts (`odoo/orm/`, `models.Constraint`, `ir.access.csv`, `<list>`).
- **Compact JSON default**: structured JSON output by default (bounded for agent contexts) plus `--format text` for human reading.

## `addons_path` Resolution Cascade

1. Explicit flags (`--addons-path`, `--odoo-src`, `--config <odoo.conf>`).
2. `odoo.conf` or `odoo/auto/odoo.conf` found at `--root` or walking up parent directories (max 6 levels). Container paths like `/opt/odoo/...` inside a Doodba workspace are automatically remapped to `<doodba_root>/odoo/...` and reported in `env`.
3. Doodba layout: `<doodba_root>/odoo/auto/addons` and/or `<doodba_root>/odoo/custom/src/addons.yaml` (commented entries ignored) plus core `<doodba_root>/odoo/custom/src/odoo/{addons,odoo/addons}`.
4. Generic fallback: `--root` and its immediate subdirectories containing `__manifest__.py` (emitting a warning if no core `odoo/release.py` is located).

## Subcommands (v0.1)

| Subcommand | Output |
|---|---|
| `env` | Detected `release.py` series, local addon manifest versions, git branch, edition (`community` / `enterprise`), resolved `addons_path`, remappings, and **discrepancies**. |
| `deps <module>` | Transitive `depends` in topological load order, active reverse dependents, satisfied `auto_install` bridges, missing deps, and host paths. |
| `model <model>` | Inheritance chain (`_name` / `_inherit` / `_inherits`) ordered by module load order, fields, methods, decorators, constraints, and ACL rows (`ir.model.access.csv` / `ir.access.csv`). |
| `xml <mod.xmlid>` | Ancestor chain + descendant tree (ordered by module load order & `priority`) across `<record model="ir.ui.view">`, QWeb `<template inherit_id>`, and `<t t-call>`, with `<xpath>` and `file:line`. |
| `verify-refs <module>` | Validates `ref`, `inherit_id`, `t-call`, `model`, and ACL CSV refs; separates `missing_ref`, `undeclared_dependency` (exists in `addons_path` but missing from `depends`), and `dynamic_ref` (informational). Exits `1` on errors. |

## Slices

- [x] Slice 1 — Repo, spec, `addons_path` resolver & `env`
- [ ] Slice 2 — `tree-sitter-python` `__manifest__.py` parser & `deps`
- [ ] Slice 3 — Parallel Python AST (`rayon`) & `model`
- [ ] Slice 4 — XML/QWeb (`roxmltree`) & `xml` + `verify-refs`
- [ ] Slice 5 — Release binary polish, docs & optional ODF v2 integration
