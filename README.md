# `odoo-inspect`

Fast, static, read-only Rust CLI for inspecting **Odoo 16–20** codebases:

- **`env`** — detect version (`release.py`, `__manifest__.py`, git branch), edition, `addons_path`, Doodba remaps, and discrepancies.
- **`deps <module>`** — transitive `depends` (topological order), reverse dependents, and `auto_install` bridges.
- **`model <model>`** — `_name`/`_inherit`/`_inherits` chain, fields, methods, constraints, and ACL rows (`ir.model.access.csv` / `ir.access.csv`).
- **`xml <mod.xmlid>`** — full view & QWeb template inheritance tree (`<record>`, `<template inherit_id>`, `<t t-call>`, `<xpath>`).
- **`verify-refs <module>`** — catch `missing_ref`, `undeclared_dependency`, and informational `dynamic_ref` (`exit 1` on errors).

See [docs/spec.md](docs/spec.md) for architecture and slice status.

## Build & Test

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

## License

MIT
