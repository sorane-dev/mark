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
