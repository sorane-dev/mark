# soraneMark VS Code Extension

Provides full `sorane-lsp` integration for Markdown files in Visual Studio Code:

- Semantic tokens (including dimmed omitted edition blocks)
- Code lens for `@policy:` / `[[entity:id]]` references and FEEL decision verification
- Workspace file watching for `.md` files and `sorane-mark.toml`
- `source.fixAll.soraneMark` quick fixes on save
- Live scroll-synced Webview preview (`sorane/renderPreview` with `data-source-line`)
- Status bar switcher for `profile` / `audience` / `targets`
- Specification dependency graph viewer (`soraneMark.showSpecGraph`)
- TextMate syntax injection for Sorane directives, variables, ruby, emphasis dots, CriticMarkup, and cross-references
- Bundled JSON Schemas for `sorane-options.json` and `sorane-lint.json`

## Build & Run Locally

```sh
cd editors/vscode
npm install
npm run compile
```

Then open `editors/vscode` in VS Code and press `F5` to launch an Extension
Development Host. Ensure `sorane-lsp` is on your `PATH`, or configure
`soraneMark.serverPath` in VS Code settings.
