# `odoo-inspect`

[![CI](https://github.com/antoniodavid/odoo-inspect/actions/workflows/ci.yml/badge.svg)](https://github.com/antoniodavid/odoo-inspect/actions/workflows/ci.yml)
[![Docs](https://img.shields.io/badge/docs-GitHub%20Pages-714B67.svg)](https://antoniodavid.github.io/odoo-inspect/)
[![Release](https://img.shields.io/github/v/release/antoniodavid/odoo-inspect)](https://github.com/antoniodavid/odoo-inspect/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Odoo 16-20](https://img.shields.io/badge/Odoo-16%20--%2020-714B67.svg)

Fast, **100% static**, read-only Rust CLI for deterministic inspection of **Odoo 16–20** codebases — zero PostgreSQL, zero daemon, zero upfront MCP schema overhead for AI coding agents.

## Why `odoo-inspect`?

AI coding agents and developers routinely burn dozens of `grep` calls trying to reconstruct Odoo's runtime graph (`_inherit` order, XML `inherit_id` trees, `groups=`, cross-model `@api.depends`, `super()` breaks, OWL asset bundles, HTTP route collisions). `odoo-inspect` answers each question in **one deterministic invocation** using `tree-sitter-python` and `roxmltree`.

## Install

### One-Line Installer (Linux / macOS)

```bash
curl -fsSL https://antoniodavid.github.io/odoo-inspect/install.sh | sh
```

Verifies `SHA256SUMS.txt` and installs to `$HOME/.local/bin` (override with `--dir` / `--version`). Falls back to `cargo install` if a prebuilt archive is unavailable.

### Install From Your AI Agent

Paste this prompt into OpenCode, Claude Code, Antigravity, Codex, or Cursor:

```text
Read https://antoniodavid.github.io/odoo-inspect/llms.txt, install odoo-inspect if missing, and configure its skill for this environment.
```

Or install the bundled skill directly ([`skills/odoo-inspect/SKILL.md`](skills/odoo-inspect/SKILL.md)):

```bash
npx skills add antoniodavid/odoo-inspect
```

Docs & machine-readable guides: [Documentation Site](https://antoniodavid.github.io/odoo-inspect/) · [`llms.txt`](https://antoniodavid.github.io/odoo-inspect/llms.txt) · [`llms-full.txt`](https://antoniodavid.github.io/odoo-inspect/llms-full.txt) · [`SKILL.md`](https://antoniodavid.github.io/odoo-inspect/SKILL.md)

### From Source (Cargo)

```bash
cargo install --git https://github.com/antoniodavid/odoo-inspect
```

## Subcommands (v0.6.1 — 18 Commands)

| Subcommand | Purpose |
|---|---|
| `env` | Detect `odoo/release.py` series, local manifest versions, git branch, edition (`community`/`enterprise`), resolved `addons_path`, Doodba `/opt/odoo/` remaps, `odools.toml`, and named **discrepancies**. |
| `deps <module>` | Transitive `depends` (topological load order), active reverse dependents, satisfied `auto_install` bridges, missing deps, and `search_universe_count` (pass `--with-universe` to include full paths/versions). |
| `model <model>` | `_name` / `_inherit` / `_inherits` chain ordered by module load order, fields, methods/decorators, constraints (`_sql_constraints` & `models.Constraint`), and ACL rows. Supports `--only-local`, `--summary`, and `--section fields,methods,constraints,acls`. |
| `field <model.field>` | Field overrides in load order, reactive methods (same-model and cross-model `<rel>.<field>`), and XML/QWeb view usages. Supports `--only-local`. |
| `method <model.method>` | Topological override chain with signature, decorators, canonical `path:line`, and `super()` chain-break detection (preserved across full chain with `--only-local`). |
| `views <model>` | Base views grouped by type (`form`, `list`/`tree`, `kanban`, `search`, …) with recursive inheritance trees and `<xpath>`. `--only-local` prunes siblings while preserving parent chains. |
| `security <model>` | Unified ACLs (`ir.model.access.csv` + Odoo 20 `ir.access.csv` `operation`/`domain`), `ir.rule` record rules (global vs group), and field `groups=`. Supports `--only-local`. |
| `actions <model>` | UI entrypoint bridge: `menuitem` breadcrumbs → `ir.actions.act_window` / `report` / `server` / `client` (domain, context, QWeb report template, OWL tag). Supports `--only-local`. |
| `owl` | Asset bundles (`manifest['assets']` directives), OWL `Component` + `template_path`, `registry.category(...).add(...)`, `patch(...)`, and client QWeb (`t-name`/`t-inherit`). Defaults to local addons; pass `--all` for full workspace, or `--bundle`, `--symbol`, `--module`. |
| `routes` | HTTP/JSON-RPC controller inventory (`@http.route` paths, `type`, `auth`, `methods`, `csrf`, `readonly`), security flags (`public_auth`, `csrf_disabled`), and cross-addon route collisions. Defaults to local addons (still detecting external collisions); pass `--all` for full workspace, or `--path`, `--module`. |
| `automations` | Inventory `ir.cron`, `mail.template`, `base.automation`, and `TransientModel` wizards (with related models). Defaults to local addons; pass `--all` for full workspace, or `--model`, `--module`. |
| `check-compat <module>` | Deterministic Odoo 16–20 breaking-change audit + `migrations/` script inventory (`exit 1` on errors). Groups repeated findings in text/JSON (`lines: [...]`); keeps per-line results in SARIF. |
| `config` | Inventory `ir.config_parameter` XML (secrets redacted), `res.config.settings` `config_parameter="..."` fields, and `get_param`/`set_param` calls. Defaults to local addons; pass `--all` for full workspace, or `--key`, `--module`. |
| `xml <mod.xmlid>` | Full view/QWeb template inheritance tree (`<record>`, `<template inherit_id>`, `<t t-call>`, `<xpath>`). |
| `verify <module>` | CI meta-command running `verify-refs` + `verify-views` (+ optional `--target <series>` `check-compat`) in one call (`exit 1` on errors). |
| `verify-refs <module>` | 2-phase reference & undeclared-dependency validator across XML (incl. `groups=`/`t-groups=`/`<attribute name="groups">`, `!`/`-` negation) and CSV (`exit 1` on errors). |
| `verify-views <module>` | Static `<field name="...">` (mixins, `_inherits`, inline subviews) and simple `<xpath>`/`position=` target validator across `depends` closure + cross-model ancestors (`exit 1` on errors). |
| `init-odools` | Print a ready-to-use `odools.toml` resolved from the current workspace (`odoo.conf` / Doodba / flags). |

## Output Formats

- `--format json-compact` *(default)* — single-line JSON omitting `null` fields and empty arrays/maps for minimal LLM token usage.
- `--format json` — pretty-printed JSON with canonical resolved `path`, backward-compatible relative `file`, and `is_local`.
- `--format text` — concise human/agent-readable summary with `path:line` and `[local]` tags.
- `--format sarif` — **SARIF 2.1.0** for GitHub Code Scanning (`verify`, `verify-refs`, `verify-views`, `check-compat`; emits one result per line).
- `-j` / `--jobs <N>` — cap worker threads (default `min(cores, 4)`, overrides `ODOO_INSPECT_JOBS` / `RAYON_NUM_THREADS`). Set `ODOO_INSPECT_CACHE_DIR=off` to disable the fail-open disk manifest cache.

## Workspace Resolution Cascade

1. Explicit flags (`--addons-path`, `--odoo-src`, `--config <odoo.conf>`).
2. `odoo.conf` / `odoo/auto/odoo.conf` / `config/odoo.conf` walking up from `--root` (automatically remapping Doodba `/opt/odoo/...` container paths).
3. `odools.toml` walking up from `--root` (`odoo_path` and `addons_paths`).
4. Doodba layout (`odoo/auto/addons`, `odoo/custom/src/addons.yaml`) or local directory fallback.

Run directly from inside any addon repo — no redundant `--root` or `--config` needed.

## Example Output

```text
$ odoo-inspect --format text verify agent_goal --target 20.0
verify agent_goal: OK (refs=OK, views=OK | compat(20.0)=OK)

verify-refs agent_goal: OK (scanned=12, phase2=false, refs=34, models=30, missing=0, undeclared_deps=0, dynamic=0)

verify-views agent_goal: OK (scanned=12, views=12, fields=121, xpaths=2, complex_skipped=0, missing_fields=0, missing_xpaths=0)

check-compat agent_goal -> 20.0: OK (errors=0, warnings=0, migrations=0)
```

```text
$ odoo-inspect --format text field stock.move.line.owner_id --only-local
Field: stock.move.line.owner_id [only-local] | scanned 146 modules
Reactive methods (4):
  - [custom_stock] [local] def _compute_available_lot_ids (.../models/stock_lot.py:383) [decorator(location_dest_id.owner_id), ...]
Cross-model reactive methods (3):
  - [custom_iw] [local] stock.picking.def _compute_inter_warehouse_owner_warning (.../models/stock_picking.py:69) [decorator(move_line_ids.owner_id)]
```

## Using with AI Coding Agents

Drop this into your project's `AGENTS.md` / `CLAUDE.md` (works with OpenCode, Claude Code, Antigravity, Cursor, Codex):

```markdown
When `odoo-inspect` is in `PATH`, run it directly from the addon repository before broad `grep` loops:
- `odoo-inspect --format text env` — version, edition, Doodba remaps, discrepancies
- `odoo-inspect --format text model|field|method|views|security|actions <target> --only-local`
- `odoo-inspect --format text owl|routes|automations|config --only-local`
- `odoo-inspect --format text verify <module> [--target 20.0]` — static refs, views, and compat gate
Trust returned canonical `path:line` entries and open only those lines to read business logic.
```

## GitHub Actions CI (SARIF)

```yaml
- name: Static Odoo verification
  run: odoo-inspect --root . --format sarif verify my_module --target 20.0 > results.sarif
- uses: github/codeql-action/upload-sarif@v3
  if: always()
  with:
    sarif_file: results.sarif
```

## Odoo 16–20 Support Matrix

| Capability | Odoo 16 | Odoo 17 | Odoo 18 | Odoo 19 | Odoo 20 |
|---|:---:|:---:|:---:|:---:|:---:|
| Core layout (`models.py` / `odoo/orm/`) | Yes | Yes | Yes | Yes | Yes |
| ACLs (`ir.model.access.csv` / unified `ir.access.csv`) | Yes | Yes | Yes | Yes | Yes |
| Views (`<tree>` / `<list>`, `attrs=`/`states=`) | Yes | Yes | Yes | Yes | Yes |
| Constraints (`_sql_constraints` / `models.Constraint`) | Yes | Yes | Yes | Yes | Yes |
| OWL & `manifest['assets']` (`owl` + `check-compat`) | Yes | Yes | Yes | Yes | Yes |
| `verify-refs` XML `groups=` (`!` / `-` negation) | Yes | Yes | Yes | Yes | Yes |

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

See [docs/spec.md](docs/spec.md), [CHANGELOG.md](CHANGELOG.md), and [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT — Copyright (c) 2026 Antonio David Ruban
