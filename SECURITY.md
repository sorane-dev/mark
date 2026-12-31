# Security Policy

## Supported Versions

Security fixes are maintained on the latest minor release series of `sorane-mark` and its corresponding npm / WebAssembly package (`@sorane/mark`).

For `sorane-xml` / `@sorane/xml` and the standalone / strict-CSP 公文書ビューア, see [`sorane-dev/xml`](https://github.com/sorane-dev/xml/blob/main/SECURITY.md). For `sorane-typeset` / `@sorane/typeset`, see [`sorane-dev/typeset`](https://github.com/sorane-dev/typeset/blob/main/SECURITY.md).

| Release Series | Supported |
| --- | --- |
| Latest `v1.x` (`sorane-mark`) | Yes |
| Older minor releases | Best-effort advisories; upgrade to latest |

## Reporting a Vulnerability

Please **do not** report security vulnerabilities through public GitHub issues or pull requests.

1. Use GitHub Private Vulnerability Reporting (Security Advisories) on [`sorane-dev/mark`](https://github.com/sorane-dev/mark/security/advisories/new).
2. Include, where possible:
   - Affected crate, binary, or npm package (`sorane-mark`, `sorane-render`, `sorane-preview`, `sorane-lsp`, `sorane-mcp`, `@sorane/mark`)
   - Minimal reproduction input (e.g., Markdown, YAML, SVG, or diagram sample) and expected vs actual behavior
   - Impact assessment (e.g., HTML/XSS sanitization bypass, parser DoS, preview/LSP/MCP workspace traversal)

### Response Targets

- **Acknowledgement**: within 3 business days
- **Initial triage and severity classification**: within 7 business days
- **Coordinated disclosure**: patch release, regression test, and GitHub Security Advisory (with CVE assignment where applicable) once a fix is verified

## Security Architecture & Boundaries

- **Memory safety**: `#![forbid(unsafe_code)]` is enforced across the library (`src/lib.rs`) and all four CLI binaries (`sorane-render`, `sorane-preview`, `sorane-lsp`, `sorane-mcp`).
- **HTML/SVG sanitization, secret redaction, and bounded parsing**: `sorane-mark` enforces bounded recursion/expansion across Markdown, front-matter variables, FEEL, EBNF, ASN.1 DER, CBOR, XML/SVG, and custom lint regexes, strict HTML/URL allowlisting, automatic secret masking (including `source=full` / `layout=source` disclosures by default), symlink-confined batch output writes, and deterministic adversarial fuzz/property regression suites (`tests/security_and_robustness.rs`, `tests/v1_adversarial_fuzz.rs`, `tests/fuzz_robustness.rs`, `fuzz/`).
- **Local preview server & LSP**: `sorane-preview` binds exclusively to `127.0.0.1` with a random capability URL token, enforces bounded document/include reads, SSE client caps, `Referrer-Policy: no-referrer`, and JSON `Content-Type` / `Sec-Fetch-Site` CSRF checks on `POST /sync`. `sorane-lsp` enforces bounded workspace traversal depth.
- **Supply-chain transparency**: Release workflows publish pinned GitHub Actions SHAs, reproducible path-remapped binaries checked for leaked host paths, `SHA256SUMS.txt`, npm provenance attestations, and package-scoped CycloneDX 1.6 SBOMs (`scripts/generate-sbom.mjs`).
