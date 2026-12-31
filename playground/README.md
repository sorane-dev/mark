# soraneMark Browser Playground

A zero-dependency, **Strict-CSP**, fully offline browser Playground powered by the split `@sorane/mark` WebAssembly package.

## Features

- **Zero `'unsafe-inline'`, zero CDN, zero server upload**: Everything renders client-side in WebAssembly.
- **Live Audience Boundary Toggle**: Switch between `external` (public) and `internal` to verify in real time that `:::internal-only` sections and `[redacted: ...]` spans never leak into Preview, AI Markdown, or RAG Chunks.
- **Multi-View Inspector**: Inspect HTML Preview, Lint diagnostics (with domain profiles), extracted Spec IR, FEEL Decision Table verification, AI-ready Markdown, and RAG chunks side by side.

## Run Locally

```bash
# 1. Build the split @sorane/mark Wasm bundle into playground/dist
./wasm/build.sh playground/dist

# 2. Serve locally over HTTP (required for ES modules & WebAssembly streaming)
python3 -m http.server --directory playground 8080
```

Then open `http://localhost:8080/` in your browser.
