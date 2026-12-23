# AGENTS.md — `odoo-inspect`

Static, read-only Rust CLI (`odoo-inspect`) for deterministic Odoo 16–20 codebase inspection.

## Source Pointer

- **`docs/spec.md`** — canonical v0.5 CLI spec, resolution cascade, all 18 subcommands, and slice checklist.

## Invariants

- Keep analysis **100% static and read-only**: zero database connections, zero mutations to inspected Odoo repos, zero daemon state.
- Keep `src/lib.rs` cleanly separated from `src/cli.rs`.
- Use real AST/XML parsers (`tree-sitter-python`, `roxmltree`); avoid fragile regexes for Python dicts or XML tags.
- Verify every slice with `cargo test`, `cargo clippy --all-targets -- -D warnings`, and real read-only runs against local Odoo checkouts.
- Commit cleanly per slice; never push without explicit user instruction.
