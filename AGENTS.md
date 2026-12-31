# AGENTS.md — `sorane-dev/mark`

This repository provides `sorane-mark` (pure-Rust/Wasm Markdown, diagrams, specification fences, `[spec-suite]`, FEEL decision verifier, legal XML/IR, SARIF lint, LSP, `sorane-preview`, and `@sorane/mark`).

- **Conformance Tier**: Tier 2
- **License**: `MIT OR Apache-2.0` (clean-room only; never copy code from `AGPL-3.0-only` or CLA-restricted repositories)

## Normative Hierarchy

Follow the `sorane-dev` English-canonical normative hierarchy hosted in [`sorane-dev/sorane`](https://github.com/sorane-dev/sorane):

1. **`SORANE-SEC-GL`**: https://sorane.dev/security/toc.html
2. **`SORANE-ARCH`**: https://sorane.dev/architecture/toc.html
3. **`SORANE-CODE`**: https://sorane.dev/coding-practice/toc.html

## Repository Invariants

- **Content Does Not Execute (`POL-NO-EXEC-CONTENT`)**: Documents, front matter, and diagram/spec fences MUST stay strictly non-executable data; reject external CSS URLs in SVG, unsafe `javascript:`/`data:` URLs, and raw scripts unless explicitly allowed under hardened rules.
- **Memory safety & bounded parsing (`CODE-RUST-01`, `CODE-RUST-03`)**: Preserve `#![forbid(unsafe_code)]`, `wasm32-unknown-unknown` compatibility, explicit size/depth/cell/step limits, and deterministic output ordering.
- **SemVer, Schemas & Auto-Docs (`CODE-TEST-02`)**: Follow [docs/v1-stability-policy.md](docs/v1-stability-policy.md). Keep `schemas/*.schema.json` (hosted at `https://sorane.dev/schemas/`), `editors/vscode/schemas/`, `wasm/loader.d.mts`, and `sorane-render --fences-markdown` / `--lint-rules-markdown` in sync.
- **Adversarial tests (`CODE-TEST-01`)**: Add regression cases to `tests/v1_adversarial_fuzz.rs` or `tests/security_and_robustness.rs` for every parser or sanitizer fix.

## Local Verification

```bash
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo check --locked --target wasm32-unknown-unknown --lib
cargo test --locked
```
