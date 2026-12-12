# Contributing to CrabSpace

Thank you for your interest in contributing to **CrabSpace**!

## Guiding Principles

CrabSpace prioritizes, in strict order:
1. **Data safety** — never delete protected paths, always default to system Trash, re-validate before execution.
2. **Measurement accuracy** — mutually exclusive categories, explicit unaccounted OS bytes, no fabricated history or SMART data.
3. **Performance & low RAM** — keep the UI thread free of blocking I/O and SQLite work.
4. **Minimalist desktop UX** — flat, clean, responsive, local-first.

## Local Development

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --release
```

## Submitting a Pull Request

1. Fork the repository and create a descriptive branch (`feat/...` or `fix/...`).
2. Add unit or integration tests for any new logic (destructive tests must only touch `tempfile::TempDir`).
3. Ensure `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` all pass.
4. Open a Pull Request describing the motivation, changes, and verification steps.
