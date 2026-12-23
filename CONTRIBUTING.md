# Contributing to `odoo-inspect`

Thanks for helping make Odoo static inspection faster and more reliable!

## Core Invariants

1. **100% static and read-only**: zero database connections, zero mutations to inspected repositories, zero background daemons.
2. **Real parsers over fragile regexes**: use `tree-sitter-python` for Python/manifests and `roxmltree` for XML/QWeb.
3. **Library/CLI separation**: analysis logic belongs in `src/*_cmd.rs` exported from `src/lib.rs`; `src/cli.rs` handles parsing and rendering.
4. **Backward-compatible JSON**: keep existing fields (such as relative `file`) when adding new fields.
5. **Cross-platform tests**: guard symlink-based fixture tests with `#[cfg(unix)]`.

## Development Checks

Before opening a PR, make sure all checks pass:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

When adding a new subcommand or rule, include:

- An integration test written failing-first (RED -> GREEN).
- Read-only verification against real Odoo 16–20 addons whenever practical.
- Concise updates to `README.md` and `docs/spec.md`.
