# soraneMark Zed Extension

Integrates `sorane-lsp` into Zed for Markdown documents with semantic tokens,
code lens, workspace cross-references, `source.fixAll`, diagnostics, and
single-source edition support.

## Install Locally (Dev Extension)

1. Open Zed and run `zed: install dev extension`.
2. Select the `editors/zed` directory from this repository.
3. Open any `.md` file. The extension resolves `sorane-lsp` in this order:
   1. Explicit `lsp.sorane-lsp.binary.path` in Zed `settings.json`
   2. `sorane-lsp` on your `PATH`
   3. Automatic download from `sorane-dev/mark` GitHub Releases (`sorane-mark-<version>-<target>.{tar.gz,zip}`)

## Settings Example

```json
{
  "lsp": {
    "sorane-lsp": {
      "binary": {
        "path": "/path/to/sorane-lsp",
        "arguments": ["--profile", "public"]
      },
      "settings": {
        "options": {
          "audience": "external",
          "heading_ids": "docs"
        },
        "lint": {
          "profile": "gov-accessible"
        }
      }
    }
  }
}
```

## Schema Validation for `sorane-mark.toml`

With Zed's TOML (Taplo) extension installed, associate the generated schema in
your `sorane-mark.toml` header:

```toml
#:schema https://raw.githubusercontent.com/sorane-dev/mark/main/schemas/sorane-mark.toml.schema.json
```

Or generate a local copy via `sorane-render --schema config > sorane-mark.toml.schema.json`.

## Release & Distribution

1. Keep `editors/zed/Cargo.toml` and `editors/zed/extension.toml` synchronized with the root `Cargo.toml` version (verified in CI by `node scripts/check-editor-extensions.mjs`).
2. Tagging `v<version>` publishes the prebuilt `sorane-mark-<version>-<target>.{tar.gz,zip}` archives that `editors/zed/src/lib.rs` downloads automatically.
3. For the Zed Extensions Registry (`zed-industries/extensions`), update the `sorane-mark` submodule commit and `extensions.toml` version to the matching release tag.

