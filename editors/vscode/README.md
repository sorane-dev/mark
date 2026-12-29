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

## Install from GitHub Releases

Download `sorane-mark-<version>.vsix` from the
[GitHub Releases](https://github.com/sorane-dev/mark/releases/latest) page and install it:

```sh
code --install-extension sorane-mark-<version>.vsix
```

When opening a Markdown document, the extension resolves `sorane-lsp` in this order:

1. Explicit `soraneMark.serverPath` setting
2. `sorane-lsp` on your `PATH`
3. Cached binary downloaded via **soraneMark: Download / Update sorane-lsp Binary** (`soraneMark.installServer`), verified against `SHA256SUMS.txt` from GitHub Releases

## Build & Package Locally

```sh
cd editors/vscode
npm install
npm run compile
npm run package
```

Then open `editors/vscode` in VS Code and press `F5` to launch an Extension
Development Host, or install the generated `.vsix` file. Ensure `sorane-lsp` is
on your `PATH`, configure `soraneMark.serverPath`, or run
`soraneMark: Download / Update sorane-lsp Binary`.

