# Security Policy

## Supported Versions

Security fixes are maintained on the latest minor release series of the `sorane-dev/mark` workspace crates (`sorane-mark`, `sorane-typeset`) and their corresponding npm / WebAssembly packages (`@sorane/mark`, `@sorane/typeset`).

For `sorane-xml`, `sorane-gov-xml`, `@sorane/xml`, `@sorane/gov-xml`, and the standalone / strict-CSP 公文書ビューア, see the dedicated security policy in [`sorane-dev/xml`](https://github.com/sorane-dev/xml/blob/main/SECURITY.md).

| Release Series | Supported |
| --- | --- |
| Latest `v0.14.x` (`sorane-mark` / `sorane-typeset`) | Yes |
| Older minor releases | Best-effort advisories; upgrade to latest |

## Reporting a Vulnerability

Please **do not** report security vulnerabilities through public GitHub issues or pull requests.

1. Use GitHub Private Vulnerability Reporting (Security Advisories) on [`sorane-dev/mark`](https://github.com/sorane-dev/mark/security/advisories/new).
2. Include, where possible:
   - Affected crate, binary, or npm package (`sorane-mark`, `sorane-typeset`, `sorane-preview`, `sorane-lsp`)
   - Minimal reproduction input (e.g., Markdown, CSS, SVG, or WebPub sample) and expected vs actual behavior
   - Impact assessment (e.g., HTML/XSS sanitization bypass, parser DoS, preview/LSP workspace traversal)

### Response Targets

- **Acknowledgement**: within 3 business days
- **Initial triage and severity classification**: within 7 business days
- **Coordinated disclosure**: patch release, regression test, and GitHub Security Advisory (with CVE assignment where applicable) once a fix is verified

## Security Architecture & Boundaries

- **HTML/SVG sanitization and deterministic rendering**: `sorane-mark` enforces bounded parsing, strict HTML/URL filtering, and deterministic adversarial fuzz/property regression suites (`tests/security_and_robustness.rs`, `tests/fuzz_robustness.rs`, `fuzz/`).
- **Bounded PDF typesetting**: `sorane-typeset` enforces strict SVG, WebPub, and MathML resource limits without shelling out to external browsers.
- **Supply-chain transparency**: Release workflows publish pinned GitHub Actions SHAs, reproducible path-remapped binaries checked for leaked host paths, `SHA256SUMS.txt`, npm provenance attestations, and package-scoped CycloneDX 1.6 SBOMs (`scripts/generate-sbom.mjs`).
