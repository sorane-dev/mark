# `sorane-mark` Python Bindings

Python bindings for [`sorane-mark`](../../README.md) focused on **audience-isolated RAG chunking**, **AI-ready Markdown export**, **semantic specification extraction**, **FEEL decision verification**, and **offline linting**.

## Why use `sorane-mark` from Python?

- **Security boundary before chunking**: `sorane_mark.chunk()` defaults to `audience="external"`, stripping `:::internal-only` sections and masking `[redacted: ...]` / literal secrets **before** headings, tables, or chunks are generated.
- **RAG-friendly structure**: Preserves heading ancestry, repeats GFM table headers across splits (`repeat_table_headers=True`), attaches referenced footnotes, and expands structured fences into readable text.
- **Zero-network, deterministic Rust core**: Runs natively via PyO3 (`maturin`) or via a local `sorane-render` binary fallback (`SORANE_RENDER_BIN`).

## Quick Start

```python
import sorane_mark

# Safe public RAG chunking (strips internal-only & redacted blocks by default)
chunks = sorane_mark.chunk(markdown_text, max_chars=1000, overlap_chars=120)

# Extract semantic specifications & verify FEEL decision tables
specs = sorane_mark.extract_specs(spec_markdown)
verification = sorane_mark.verify_decisions(spec_markdown)
assert verification["ok"]

# Detect breaking specification changes between revisions
diff = sorane_mark.diff_specs(before_md, after_md)
if diff["has_breaking_changes"]:
    raise SystemExit("Breaking specification change detected")
```

## Building the Native PyO3 Extension

```bash
cd bindings/python
pip install maturin
maturin develop --release
python3 -m unittest discover -s tests
```
