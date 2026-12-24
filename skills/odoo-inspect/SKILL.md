---
name: odoo-inspect
description: "Use when inspecting, auditing, or verifying an Odoo 16-20 codebase before broad grep loops: detects version/edition/discrepancies, traces _inherit chains, fields, cross-model reactives, method super() breaks, views, XML IDs, security, actions, OWL assets, HTTP routes, automations, config parameters, and Odoo 16-20 compatibility. Installs the odoo-inspect CLI if missing."
license: MIT
metadata:
  author: antoniodavid
  version: "0.6.1"
---

# `odoo-inspect`

Deterministic, 100% static, read-only Rust CLI for **Odoo 16–20** codebases (zero PostgreSQL, zero daemon). Use it as your structural map before broad `grep` loops.

## 1. Ensure Installed

Check availability first:

```bash
command -v odoo-inspect && odoo-inspect --version
```

If missing, install the prebuilt binary (Linux `x86_64` / macOS `arm64`, `x86_64`) with checksum verification, falling back to Cargo when needed:

```bash
curl -fsSL https://antoniodavid.github.io/odoo-inspect/install.sh | sh
```

Fallback (any platform with Rust/Cargo):

```bash
cargo install --git https://github.com/antoniodavid/odoo-inspect
```

Done when `odoo-inspect --version` succeeds.

## 2. Invocation Rules

- **Run directly from the addon repository working directory.** `--root .` auto-detects `odoo.conf` (remapping Doodba `/opt/odoo/` container paths), `odools.toml`, `addons.yaml`, and core `odoo/release.py`. Pass `--root`, `--config`, `--addons-path`, or `--odoo-src` only when inspecting outside the current directory.
- **Skip `--help` probing** — use the command signatures below directly.
- **Prefer `--format text`** for compact reading. Default JSON output is single-line `--format json-compact` (omitting `null` fields and empty arrays; pass `--format json` for pretty JSON, and `--format sarif` for CI uploads on `verify`, `verify-refs`, `verify-views`, `check-compat`).
- **Local-by-default inventory:** `owl`, `routes`, `automations`, and `config` default to local addons when `--root` contains local modules (pass `--all` to scan the full workspace; `routes` still checks collisions against external addons). Pass `--only-local` on `model`, `field`, `method`, `views`, `security`, and `actions`.
- **Keep `model` compact:** pass `--summary` or `--section fields,methods,constraints,acls` when you do not need every member of a large base model.

## 3. Command Reference (18 Subcommands)

| Command | Flags | Purpose / Exit code |
|---|---|---|
| `env` | — | Detect `odoo/release.py` series, edition, `addons_path`, Doodba remaps, `odools.toml`, and named discrepancies. |
| `deps <module>` | `--with-universe` | Transitive `depends` (topological load order), reverse dependents, satisfied `auto_install` bridges, missing deps, `search_universe_count` (`--with-universe` adds paths/versions). |
| `model <model>` | `--module <m> --limit <n> --include-tests --only-local --summary --section <s>` | `_name`/`_inherit`/`_inherits` chain, fields, methods, constraints, and ACL rows (`--section`: `fields,methods,constraints,acls`). |
| `field <model.field>` | `--module <m> --only-local` | Field overrides, same-model & cross-model reactive decorators (`<rel>.<field>`), and XML/QWeb usages. |
| `method <model.method>` | `--module <m> --only-local` | Topological override chain, signatures, decorators, `path:line`, and `super()` chain-break check. |
| `views <model>` | `--module <m> --only-local` | Base views grouped by type with recursive inheritance trees and `<xpath>`. |
| `security <model>` | `--module <m> --only-local` | ACLs (`ir.model.access.csv` + Odoo 20 `ir.access.csv`), `ir.rule` (global vs group), and field `groups=`. |
| `actions <model>` | `--module <m> --only-local` | `menuitem` breadcrumbs to `act_window` / `report` / `server` / `client` actions. |
| `owl` | `--module <m> --bundle <b> --symbol <s> --only-local --all` | `manifest['assets']` bundles, OWL `Component` + `template_path`, registries, `patch()`, client QWeb (local by default). |
| `routes` | `--module <m> --path <p> --only-local --all` | `@http.route` inventory, flags (`public_auth`, `csrf_disabled`), and cross-addon collisions (local by default). |
| `automations` | `--model <m> --module <m> --only-local --all` | `ir.cron`, `mail.template`, `base.automation`, and `TransientModel` wizards (local by default). |
| `check-compat <module>` | `--target <series>` (default `20.0`) | Odoo 16–20 breaking-change audit + `migrations/` inventory (grouped in text/JSON; per-line in SARIF). **Exits 1 on errors.** |
| `config` | `--module <m> --key <k> --only-local --all` | `ir.config_parameter` XML (secrets redacted), `res.config.settings` fields, `get_param`/`set_param` (local by default). |
| `xml <mod.xmlid>` | `--module <m>` | View/QWeb template inheritance tree (`<record>`, `<template inherit_id>`, `<t t-call>`, `<xpath>`). **Exits 1 if not found.** |
| `verify <module>` | `--target <series>` | CI gate running `verify-refs` + `verify-views` (+ optional `check-compat`). **Exits 1 on errors.** |
| `verify-refs <module>` | — | 2-phase XML/CSV reference & undeclared-dep validator (incl. `groups=`/`t-groups=` with `!`/`-`). **Exits 1 on errors.** |
| `verify-views <module>` | — | Static `<field name="...">` and simple `<xpath>` target validator across `depends` + ancestors. **Exits 1 on errors.** |
| `init-odools` | — | Print a ready-to-use `odools.toml` resolved from the current workspace. |

## 4. Task-to-Command Recipes

- **Bug / field trace:** `env` -> `field <model.field> --only-local` -> `method <model.method> --only-local`
- **Feature discovery:** `env` -> `deps <module>` -> `model <model> --only-local` -> `views <model> --only-local`
- **Security & HTTP review:** `security <model> --only-local` + `routes --module <module> --only-local` + `config --module <module> --only-local`
- **Frontend / OWL inspection:** `owl --module <module> --only-local` + `actions <model> --only-local`
- **Odoo 16 -> 20 migration audit:** `check-compat <module> --target 20.0` + `verify <module> --target 20.0`
- **Pre-commit static gate:** `odoo-inspect --format text verify <module>` (and exit status `0`)

## 5. Trust & Efficiency Rule

Treat `odoo-inspect` output as the authoritative structural map (`path:line`, symlink-resolved canonical paths, `is_local`). Open **only** the returned `path:line` files to inspect business logic. Once `odoo-inspect` and those target files answer the question, proceed directly to the task rather than re-scanning with broad `grep` loops or reading Odoo core framework internals.

Full agent docs: <https://antoniodavid.github.io/odoo-inspect/llms-full.txt>
