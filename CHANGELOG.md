# Changelog

All notable changes to `sorane-mark` are documented in this file. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.0.0] - 2026-12-28

- **Security & Hardening:**
  - Enforced `#![forbid(unsafe_code)]` across all three binary entrypoints (`sorane-render`, `sorane-preview`, `sorane-lsp`) in addition to the library crate root.
  - **Secret redaction in `source=full` / `layout=source` / `layout=diagram`**: Masked detected literal secrets before rendering raw source disclosures across `dotenv`, `ini`, `properties`, `gitlab-ci` (including per-job `variables` auditing), `k8s`, `docker-compose`, `dockerfile`, `har`, `tfplan`, `systemd`, `jwt`, and `sd-jwt` (`mask=false` retains explicit opt-out).
  - **Parser, lint & variable-expansion bounds**: Added `MAX_FEEL_DEPTH = 32` to FEEL unary-test parsing/evaluation, fixed UTF-8 slicing panics in X.509 ASN.1 time parsing and OpenSSH `split_ssh_kv`, capped EBNF consecutive postfix operators at `MAX_NESTING_DEPTH` to prevent recursive `Drop` stack overflow, capped `LintOptions::custom_secret_patterns` at `64`, and enforced the `1 MiB` `MAX_EXPANDED_BYTES` cap on front-matter variable expansion (`resolve_markdown`).
  - **Filesystem, preview & LSP hardening**: Confined `sorane-render` batch output directory creation against intermediate symlink escapes, bounded `load_includes_from_dir` (depth `16`, `2,048` files, `2 MiB`/file, `32 MiB` total) and `WorkspaceIndex::walk_dir` (`MAX_WALK_DEPTH = 32`), capped `sorane-preview` concurrent SSE clients (`32`), added `Referrer-Policy: no-referrer` and JSON `Content-Type` / `Sec-Fetch-Site` CSRF checks on `POST /sync`, bounded preview file reads, sanitized `--title` passed to `sorane-typeset`, and eliminated a stdin pipe deadlock in `run_typesetter`.
  - Expanded `tests/security_and_robustness.rs` with regression tests covering all v1.0.0 hardening fixes.
- **Refactored & Release Polish:**
  - Consolidated 4 duplicated HTML tag-end scanners (`safe_html.rs`, `render.rs`, `fence_blocks.rs`, `dual_theme.rs`) into `util::find_html_tag_end`, reused `util::truncate_within`/`truncate_single_line`, `util::MarkdownFenceScanner`, `publication::for_each_include_ref`, `spec::value_field_str`/`value_str_list`, and `discover_project_config`, and deduplicated `src/wasm.rs` JSON/error binding boilerplate.
  - Marked LSP-only re-exports (`FenceSpec`, `default_fence_alt`, `fence_specs`, `lookup_fence_spec`) `#[doc(hidden)]`, removed dead helpers (`Server::new`, unused Map-based `field_str`), and aligned VS Code / Zed extensions, `SECURITY.md`, WASM packaging, and docs to `1.0.0`.

## [1.0.0-rc.2] - 2026-12-27

- **Added (Book Authoring & Direct Typesetting Compatibility):**
  - Added opt-in `RenderOptions::allow_safe_html`, `PublicationConfig::allow_safe_html`, `sorane-mark.toml` / Draft 2020-12 JSON Schema support, and `sorane-render --allow-safe-html` (default `false`), backed by a strict XSS-safe tag and attribute allowlist (`src/render/safe_html.rs`).
  - Re-serializes only allowed tags and attributes with entity-decoded `safe_url` checks on `href`/`src` (and `web_url` rewriting on `a[href]`), escapes HTML comments (preventing internal `<!--sorane-sl:N-->` spoofing), disallowed tags (`<script>`, `<style>`, `<iframe>`, `<svg>`, etc.), malformed tags, and prose angle-bracket placeholders (e.g., `<issuer のホスト>`), and tracks `<nav>`, `<article>`, `<header>`, `<footer>`, and `<main>` in `sectionize` container depth.
  - Preserved validated ASCII CSS classes from heading brace attributes (e.g., `# Title {.no-number}`) when `allow_safe_html` is enabled while keeping default `RenderOptions` backwards compatible.
  - Wrapped standalone VFM/Pandoc images with trailing brace attributes (`![caption](src){.figure}`, `![](src){.mermaid-figure}`) in `<figure>` (emitting `<figcaption>` when `alt` is non-empty).
  - Added integration test suite `tests/book_compat.rs`.

## [1.0.0-rc.1] - 2026-12-27

- **v1.0 Readiness — SemVer Stability, Contract Tests & Adversarial Hardening:**
  - Enforced `#![forbid(unsafe_code)]` at the crate root (`src/lib.rs`).
  - Marked 28 additional extensible public enums `#[non_exhaustive]` (`HeadingIds`, `FootnoteMode`, `Audience`, `ManualProfile`, `EditionContainerMode`, `FenceCellTone`, `FenceInline`, `FenceBlock`, `DocumentInline`, `DocumentBlock`, `SchemaTarget`, `LintError`, `LintProfile`, `LabelKind`, `LinkKind`, `SourceBlockKind`, `CvssVersion`, `FenceOutputKind`, `FenceDocumentMode`, `WritingMode`, `SlideLayoutKind`, `SlideVisualBlock`, `typesetting::Profile`, `typesetting::Font`, `SheetImage`, `LawXmlFormat`, `ReferenceStatus`, `MetadataFormat`) for strict SemVer `1.x` forward compatibility, while keeping fixed-domain enums exhaustively matchable.
  - Published `docs/v1-stability-policy.md` and added `tests/public_api_v1_contract.rs` pinning core public signatures, `Send + Sync` bounds, `#[non_exhaustive]` matching, and Draft 2020-12 JSON Schema / schema version invariants.
  - Added `tests/v1_adversarial_fuzz.rs` exercising deeply nested ASN.1 DER/CBOR/EBNF/CDDL/JSON inputs, XSS payloads, and deterministic mutation fuzzing across all new fences and pipelines with zero panics, and expanded `fuzz/fuzz_targets/fences_and_workspace.rs` with 34 new fence targets.
  - Updated `.github/workflows/release.yml` to mark prerelease tags (`*-*`) with `--prerelease` on GitHub Releases and publish prerelease `@sorane/mark` packages under the npm `next` dist-tag so `@latest` stays on stable releases.

## [0.16.0] - 2026-12-27

- **Added (Wave 1 — SDO grammars, PKI/PQC, Digital Identity, SecOps & Cloud IAM fences):**
  - `ebnf preview`: Pure-Rust ISO/IEC 14977 and W3C EBNF parser and railroad SVG renderer (`rule=`, `layout=diagram|source`, `source=full|none`).
  - `cddl preview`: Pure-Rust RFC 8610 CDDL schema preview with undefined/unused/duplicate/wildcard audits, themed rule-dependency SVG (`layout=diagram`), and `extract_specs` integration.
  - `x509 preview` / `pem preview` / `csr preview`: Pure-Rust ASN.1 DER X.509 certificate, PKCS#10 CSR, and PEM block inspection with FIPS 203/204/205 PQC OID recognition, weak-algorithm/SAN audits, and automatic private-key PEM redaction (`mask=false` to reveal).
  - `sd-jwt preview`, `did preview` / `did-doc preview`, `vc preview` / `verifiable-credential preview`: RFC 9901 SD-JWT SHA-256 disclosure matching and KB-JWT `sd_hash` checks, W3C DID Core 1.0 Document key/service audits (`method=`), and W3C Verifiable Credential 1.1/2.0 validity/proof audits.
  - `security-txt preview` / `security.txt preview`, `osv preview`, `sigma preview`, `aws-iam preview` / `iam-policy preview`: RFC 9116 `security.txt` (with OpenPGP clearsign detection), OSV Schema advisories with `calculate_cvss` scoring (`ecosystem=`, `package=`), Sigma detection rules with MITRE ATT&CK extraction and condition audits, and AWS IAM / S3 / SCP least-privilege wildcard audits (`effect=`, `action=`).
- **Added (Wave 2 — CI/CD, VPN/SSH, Observability, API extensions, CBOR/COSE & Accessibility fences):**
  - `gitlab-ci preview`, `wireguard preview` / `wg preview`, `ssh-config preview`: GitLab CI pipeline preview with secret masking and `layout=diagram` SVG DAG, WireGuard config preview with automatic `PrivateKey`/`PresharedKey` redaction and `layout=diagram` SVG topology, and OpenSSH client config hardening audits (`host=`).
  - `otel-collector preview`, `prom-rules preview` / `prometheus-rules preview`: OpenTelemetry Collector pipeline audits and `layout=diagram` SVG (`pipeline=`), plus Prometheus alerting/recording rule audits (`group=`, `severity=`).
  - `openapi-overlay preview`, `openrpc preview`, `cose preview` / `cwt preview`, `vpat` / `acr`: OpenAPI Overlay 1.0 actions, OpenRPC 1.x methods (`method=`), pure-Rust CBOR/COSE/CWT inspection with PQC algorithm awareness, and WCAG 2.1/2.2 / JIS X 8341-3 Accessibility Conformance Reports (`level=`, `status=`).
- **Added (Wave 3 — `layout=diagram` SVG upgrades & showcase example):**
  - Added pure-Rust themed `layout=diagram` / `layout=svg` (with dual-theme `<picture>` support) to existing `github-actions preview`, `docker-compose preview`, and `k8s preview` fences.
  - Added runnable showcase document `examples/identity-security-and-ops.md` and integration test suites `tests/wave1_fences.rs` and `tests/wave2_fences.rs`.
- **Refactored & Hardened:**
  - Extracted shared diagram/SVG helpers (`src/spec/diagram_util.rs`) and JSON/formatting helpers (`src/spec.rs`), eliminating remaining `.expect()` calls across the new and diagram-upgraded spec modules (#140).
  - Modularized `src/spec/x509/{mod.rs,der.rs,oids.rs}` and `src/spec/identity/{mod.rs,sd_jwt.rs,did.rs,vc.rs}`, and deduplicated repetitive LSP attribute arrays in `src/fence/registry/{attrs.rs,specs.rs}` (#140).
  - Updated VS Code and Zed editor extensions to `0.16.0` and added `[package.metadata.docs.rs]` (`all-features = true`).

## [0.15.0] - 2026-12-27

- **Changed & Extracted (Phase A — `sorane-typeset` split & XML cleanup):**
  - Extracted `sorane-typeset` / `@sorane/typeset`, legislative typesetting fixtures, and CSS Paged Media specs into the dedicated [`sorane-dev/typeset`](https://github.com/sorane-dev/typeset) repository, removing `crates/sorane-typeset` and related workspace/CI/release configuration from `sorane-mark`.
  - Updated remaining `sorane-gov-xml` / `@sorane/gov-xml` documentation and SBOM test references to `sorane-xml` / `@sorane/xml`.
- **Added & Changed (Phase B — `@sorane/mark` Wasm & editors):**
  - Switched `@sorane/mark` Wasm builds (`wasm/build.sh` and monolithic CI) to `--profile wasm-release` with optional `wasm-opt -Oz`, and enforced absolute Wasm gzip size budgets in CI (`--max-core-gzip 1350000`, `--max-module-gzip 5500000`).
  - Added `split_slides_json` and `parse_slide_deck_json` to `src/wasm.rs`, synced `wasm/loader.mjs` and `wasm/loader.d.mts` API parity across core and specification exports, and added export-parity checks to `scripts/test-wasm-package-meta.mjs`.
  - Cleared `wasm32-unknown-unknown` compiler warnings in `src/render.rs` and `src/config.rs`, and restored CI `preview-browser` archive/publication-check dependencies.
  - Updated VS Code and Zed extensions to `0.15.0`, added the `standards` lint profile to VS Code settings, and added editor manifest/schema/format checks to CI.
- **Refactored & Hardened (Phase C — features & modularity):**
  - Split `specifications` into `spec-core`, `spec-sql`, and `spec-bdd` sub-features (keeping `specifications` as a compatible meta-feature).
  - Modularized `src/spec/decision/verify.rs` and `src/spec/dispatch.rs`, and hardened non-test `unwrap()` paths in `src/myst/emit.rs` and `src/legislation.rs`.

## [0.14.0] - 2026-12-25

- **Added & Changed (`sorane-xml` `v0.12.0`):**
  - `signature`: Raised `MAX_XML_SIGNATURE_INPUT_BYTES` from 4 MiB to **16 MiB**, `MAX_C14N_BYTES` from 16 MiB to **32 MiB**, and e-Gov ZIP `MAX_METADATA_BYTES` from 16 MiB to **32 MiB** (#135).
  - `signature` (XAdES & PAdES LTV): Added `XadesLtvInfo` (`XAdES-B`/`T`/`C`/`XL`/`A`) and `PdfLtvInfo` (`PAdES-B`/`T`/`LT`/`LTA`) detection plus bounded offline extraction and PKI harvesting of XAdES `<CertificateValues>`, `<RevocationValues>` (`<CRLValues>`, `<OCSPValues>`), `<TimeStampValidationData>`, `<ArchiveTimeStamp>` (v1.3.2 / v1.4.1), and PDF `/DSS` (`/Certs`, `/CRLs`, `/OCSPs`, `/VRI`) via `CertificateValidator::with_embedded_ltv` / `TimestampValidator::with_embedded_ltv` (#135).
  - `gsi_gml` / `geo_ir`: Fixed `resolve_ring_node` / `extract_ring_spec` to include inline `<gml:curveMember><gml:Curve>` segments (including multi-segment `<gml:LineStringSegment>` curves) alongside `<gml:OrientableCurve>` and `xlink:href` members in document order, normalized relative `xlink:href` paths against the referencing file, skipped incomplete rings with unresolved `xlink:href`, and added `GeoDataset::feature_counts_by_file`, `GeoFeature::source_file`, and `FgdGmlOptions` (`allowed_srs_names`, `validate_srs`, `include_gml_attributes`) (#130, #133).
  - `landxml` / `plateau_citygml`: Added `LandXmlTinSurface::surf_type`, `LandXmlOptions`, `parse_landxml_parsed`, backwards-compatible `impl Into<LandXmlOptions>`, 3D collinear/coincident zero-area triangle rejection, and `first_descendant_text` fallback for `yearOfConstruction` (#130, #133).
  - Tests: Added `egov_official_xslt_compat.rs` covering Japanese official XSLT 1.0 patterns (JPS Shift_JIS/CP932, Hello Work `msxsl:node-set()`/`exsl:node-set()`, e-Gov `DOC` cover + nested ZIP + `../` include traversal guard), 16 MiB XML signature limit, and XAdES/PAdES LTV offline CRL harvesting (#135).
- **Added & Changed (`sorane-gov-xml` `v0.12.0`):**
  - Re-exported `LandXmlOptions`, `parse_landxml_parsed`, `XadesLtvInfo`, `PdfLtvInfo`, and all `sorane-xml` `0.12.0` enhancements (#133, #135).
  - Viewer UX & accessibility: Added multi-file selection (`multiple` XML+XSL), `#document-folder` (`webkitdirectory`), recursive folder drop packed into an in-memory stored ZIP, A4 auto-fit print layout (`#print-layout`: `auto-a4` / `a4-portrait` / `a4-landscape` / `original`), XAdES/PAdES LTV display in signature cards, skip link (`本文へスキップ`), `prefers-reduced-motion`, and enhanced `forced-colors` support (#135).
  - Strict-CSP split viewer build: Extended `assemble.mjs` and `viewer/build.sh` with `--strict-csp` (zero `'unsafe-inline'`, externalized assets, SHA-384 SRI, `manifest.json`, `SHA256SUMS.txt`) and optional same-origin `--revocation-proxy` hook while keeping standalone offline `viewer.html` strictly `connect-src 'none'` (#135).
- **Docs, Governance & Release (`sorane-mark` `v0.14.0`):**
  - Refreshed workspace READMEs, guides, `CHANGELOG.md`, and `docs/llms.txt` (#134).
  - Added `SECURITY.md`, `docs/egov-adoption-readiness.md`, zero-dependency CycloneDX 1.6 JSON SBOM generator (`scripts/generate-sbom.mjs`), viewer assembly self-test (`scripts/test-viewer-assemble.mjs`), and release workflow publishing of `sorane-gov-xml-viewer-strict-*.tar.gz` and `sorane-*.cdx.json` SBOMs (#135).

## [0.13.1] - 2026-12-25

- **Security & Fixed (`sorane-mark` `v0.13.1`):**
  - `fence` / `svg`: Added an iterative `MAX_XML_DEPTH = 256` nesting depth guard inside `parse_xml`, and routed `parse_svg_dimensions` and `html_to_blocks` through bounded `parse_xml` (#131).
  - `map/gpx`: Canonicalized validated `roxmltree` GPX documents into clean DTD/PI/comment-free UTF-8 XML prior to `gpx::read`, eliminating XML parser differentials (#131).
- **Security & Hardened (`sorane-xml` `v0.11.1`):**
  - `xml_util` / `pipeline` / `cli`: Added `DEFAULT_MAX_XML_DEPTH = 128` iterative nesting checks, `decode_xml_bytes_strict`, `XmlParseOptions::strict()`, UTF-8 BOM/declared encoding handling without Shift_JIS fallback, tightened `strip_external_doctype`, JSON pipeline limit clamping, and bounded CLI file reads (#131).
  - `zip`: Rejected multi-disk and encrypted ZIPs, added overlapping-LFH ZIP bomb detection, verified decompressed entry sizes and IEEE CRC-32 checksums, and enforced shared cumulative decompression byte budgets (#131).
  - `security_audit`: Failed closed (`safe: false`) on malformed/node-limited XML (`MalformedXml` / `UnsafeXmlEncoding` elevated to `High`), added UTF-7 BOM detection, descendant XSLT extension namespace and `<xsl:result-document>`/`<xsl:evaluate>`/AVT `document()`/`doc()`/`unparsed-text()`/`collection()` scanning, `wsu:Id` duplicate ID detection, and DTD PI skipping (#131).
  - `disarm`: Respected caller `XmlParseOptions`, hardened XML comment sanitization, enforced strict SVG attribute allowlisting (`xml:base` stripped, duplicate `href`/`xlink:href` deduplicated, CSS escapes/comments normalized with fragment-only `url(#...)`), and added content-sniffing across ZIP entries (blocking hidden archives, unsanitized HTML when `xslt` is disabled, and PDFs under `Strict` profile) (#131).
  - `sandbox`: Added `svg`, `frame`, `frameset`, `portal`, `animate`, `set`, `handler`, and `listener` to `DROPPED_BLOCK_TAGS`, handled HTML5 abrupt comments (`<!-->`, `<!--->`, `--!>`), hardened `find_tag_end` and attribute-name validation, decoded/filtered `<meta http-equiv>`, and blocked external URLs in `-webkit-image-set` / `cross-fade` / `src` (#131).
  - `xslt`: Enforced `MAX_XPATH_DEPTH = 64`, stylesheet compile depth limits, `concat()` / AVT byte bounds, `format_number()` digit caps and O(N) zero-padding, `build_keys()` step limits, and XML name / comment / DOCTYPE validation in `serialize.rs` (#131).
- **Fixed (`sorane-gov-xml` `v0.11.1`):**
  - Standalone offline viewer (`viewer.html`): Reserved the red (`data-status="bad"`) state on the top-right details button strictly for authenticity/tampering/signature verification failures, mapping static security audit findings to yellow caution (`data-status="warn"`) (#131).
  - Re-exported `DEFAULT_MAX_XML_DEPTH`, `decode_xml_bytes_strict`, and all `sorane-xml` `0.11.1` hardening improvements (#131).
- **Security (`sorane-typeset` `v0.3.1`):**
  - `font` / `pdf` / `layout`: Added `hardened_usvg_options` blocking local filesystem reads via `<image href="...">` and nested SVG/SVGZ data URIs while allowing bounded inline raster images up to 8 MiB (#131).
  - `webpub`: Added `canonicalize`-based directory containment and regular-file validation in `resolve_contained_file` to prevent symlink escapes (#131).
  - `math`: Bounded MathML recursion depth (`MAX_MATHML_DEPTH = 128`) and converted `find_math_node` to iterative traversal (#131).

## [0.13.0] - 2026-12-25

- **Added (`sorane-mark` `v0.13.0`):**
  - `slides`: Added `split_slides`, `SlideSplitOptions`, `parse_slide_directives`, and `SlideDirectives` for programmatic slide splitting (`---`/`***`/`___`, `headingDivider`, and `:::handout` containers) (#127).
  - `jwt` / `jwks`: Added RFC 9964 (`ML-DSA-44`/`65`/`87` and `AKP`) metadata notes, missing-`alg` validation for `AKP` keys, and redaction of the `AKP` private key parameter `priv` (#124).
  - `cyclonedx`: Extended CBOM 1.6/1.7 cryptographic asset previews with `nistQuantumSecurityLevel`, `classicalSecurityLevel`, `curve`, `mode`, `padding`, `executionEnvironment`, `implementationPlatform`, `certificationLevel`, and `material.size`, plus an overview `PQC readiness` summary when quantum security levels are present (#124).
- **Added & Hardened (`sorane-xml` `v0.11.0`):**
  - `disarm` (CDR): Added pure-Rust Content Disarm & Reconstruction (`disarm_xml`, `disarm_svg`, `disarm_zip`, `disarm_document`, `sha256_hex`, `DisarmProfile`, `DisarmOptions`, and `DisarmReport` with before/after SHA-256 hashes, `signature_invalidated` tracking, and SARIF 2.1.0 export via `to_sarif_json`) (#128).
  - `pipeline` & WASM: Added unified one-shot `process_document` / `processDocumentJson` and `disarmDocumentJson` APIs across Rust and `@sorane/xml` (full & compact) (#128).
  - `sandbox`: Hardened `sanitize_form_html` against mXSS parser-switching blocks (`<noscript>`, `<template>`, `<foreignObject>`, `<math>`, etc.), CSS backslash/hex escapes, `image-set(...)` external URLs, `</style>` breakouts, and external form `action`/`formaction`, plus `STRICT_SANDBOX_CSP` and `SandboxOptions::strict()` (#128).
  - `x509` & `signature`: Added zero-dependency `algorithm_oid_name` resolution for FIPS 203 ML-KEM (RFC 9935), FIPS 204 ML-DSA / HashML-DSA (RFC 9881), FIPS 205 SLH-DSA / HashSLH-DSA (RFC 9909), Composite ML-DSA (RFC 10073), and Ed25519/Ed448 OIDs, plus opt-in `experimental-pqc` verification (`certval/pqc`) across X.509, CMS, PDF (PAdES), RFC 3161 timestamps, and draft XMLDSig ML-DSA (#124).
  - Geospatial parsers (`gsi_dem`, `gsi_gml`, `landxml`, `plateau_citygml`): Added `*_with_options` bounded `XmlParseOptions` entry points, DEM whitespace tuple/cell limits/SRS allowlist/point-kind counts, FGD `OrientableCurve` and `jps:uuid` handling, LandXML `group_name` / invalid-hidden TIN tracking, and CityGML `FloodRisk` / isometric SVG extensions (#127).
- **Added & Changed (`sorane-gov-xml` `v0.11.0`):**
  - Re-exported all `sorane-xml` `0.11.0` CDR, one-shot pipeline, sandbox, PQC OID, and geospatial APIs, plus `disarmDocumentJson` and `processDocumentJson` in `@sorane/gov-xml` (#127, #128).
  - Standalone offline viewer (`viewer.html`): Added signature status color/label indicators on the details toggle (#126), static security audit card and JSON export integration, 60-second Web Worker timeout guards, client-side CDR disarm / SARIF / AI-readable Markdown export panel, and 7 WebMCP browser-agent tools (`document.modelContext ?? navigator.modelContext`, declarative `toolname` form support, and `globalThis.soraneViewerTools`) with `UNTRUSTED_DOCUMENT_CONTENT` Indirect Prompt Injection boundary separation (#128).

## [0.12.0] - 2026-12-24

- **Added & Fixed (`sorane-mark` `v0.12.0`):**
  - `slides`: Added `SlideDirectives::heading_divider`, `SlideIr::separator`, `SlideIr::handout_notes`, `***`/`___` horizontal rule splitting, Setext heading non-splitting guards, and `:::handout` containers.
  - `standards`: Recognized plain `=` CDDL rule definitions in undefined-rule checks (`lint_standards`).
  - `refactor`: Modularized `output`, `lint`, and `xslt`, unified spec dispatch, and structured IR/block paths.
- **Added & Fixed (`sorane-xml` `v0.10.0`):**
  - `gsi_dem`: Added `DemPointKind` classification and nodata-aware DEM point metadata.
  - `plateau_citygml`: Added non-building `PlateauCityFeature` parsing (`Transportation`, `Bridge`, `LandUse`, `Vegetation`, `CityFurniture`, `WaterBody`, `Relief`, `FloodArea`, `Other`), `uro:*` attributes, and raw corner extraction.
  - `gsi_gml` / `geo_ir`: Added `PolyhedralSurface` / `polygonPatches` support, `skipped_features_by_file`, `validate_srs_name`, and DKGNI `knj`/`pfName` handling.
  - `landxml`: Upgraded clothoid sampling to 8-point Gauss-Legendre quadrature, added `<ParaCurve>` vertical profile parsing, and enforced strict `i64` duplicate `<P id>` detection.
  - `xml_util`: Extended `group_integer_digits` to support leading `+` signs and arbitrary-length integers, and fixed `inspect_signature_summaries` for `<Signature>` elements inheriting a default XMLDSig namespace.
  - `jma`: Extracted generic `<Warning><Item>` area names from `<Areas>/<Area>` before falling back.
- **Changed (`sorane-gov-xml` `v0.10.0`):**
  - Re-exported all `sorane-xml` `0.10.0` IR/parser additions and fixes.
  - Standalone offline viewer (`viewer.html`): Applied Digital Agency Design System (DADS v2) color/typography/spacing/focus tokens and added an offline inline SVG favicon.

## [sorane-xml / sorane-gov-xml 0.9.0] - 2026-12-24

- **Added (`sorane-xml` / `sorane-gov-xml` `0.9.0` — Static XML Security Audit):**
  - Added static XXE, XInclude, XSLT (`document()`, `xsl:import`/`include`, script extensions), encoding-bypass (UTF-7/UTF-16), ZIP-slip/bomb, and XML Signature Wrapping (XSW) security auditing (`security_audit.rs`, `audit_xml_security*`, `audit_zip_security*`).
  - Added CLI `audit <file> [--json]` (exit `0` if safe, `1` if unsafe), WASM `audit_xml_security_json` / `auditXmlSecurityJson` (full & compact), and OWASP XXE & SAML XSW regression test suite.
- **Changed (`sorane-xml` / `sorane-gov-xml` `0.9.0` — Crate Split):**
  - Extracted general-purpose core into `crates/sorane-xml` (`sorane-xml` `0.9.0`, `@sorane/xml`, `sorane-xml` CLI) with `jp-gov` and `jp-trust-anchors` as opt-in features (zero Japanese CA DER bytes embedded in default builds).
  - Added `XmlError`, `XmlDocument`, and `XmlFenceRenderer<'a>` type aliases alongside backward-compatible `GovXmlError`, `GovDocument`, and `GovXmlFenceRenderer`.
  - Converted `crates/sorane-gov-xml` (`sorane-gov-xml` `0.9.0`, `@sorane/gov-xml`, `sorane-gov-xml` CLI, `viewer.html`) into a thin backward-compatible Japanese public-document facade enabling `jp-gov` and `jp-trust-anchors`.

## [sorane-gov-xml 0.8.3] - 2026-12-24

- **Changed (`sorane-gov-xml` `v0.8.3`):**
  - Standalone offline viewer (`viewer.html`): Default `#override-xslt-fonts` to off so XSLT official forms preserve their original fonts and fixed-width cell layouts; the override remains available as an opt-in checkbox under 表示設定.

## [sorane-gov-xml 0.8.2] - 2026-12-24

- **Changed (`sorane-gov-xml` `v0.8.2`):**
  - Standalone offline viewer (`viewer.html`): Move `印刷 / PDF` and `PDFを保存` to the left of `署名・詳細` so the right-side details toggle stays anchored without shifting horizontally when a document is opened.

## [sorane-gov-xml 0.8.1] - 2026-12-24

- **Fixed & Added (`sorane-gov-xml` `v0.8.1`):**
  - `sandbox`: Strip `target` attributes on rewritten internal package links (`data-sorane-package-href`) and inject `white-space: pre-wrap; white-space: break-spaces;` when `<pre>` CSS rules or inline styles request wrapping (`word-wrap: break-word`, `overflow-wrap: break-word|anywhere`, or `line-break: anywhere`) without specifying `white-space`.
  - Standalone offline viewer (`viewer.html`): Enable same-origin click routing for ZIP internal package links and safe external `http(s)://` links (`target="_blank" rel="noopener noreferrer"`) inside `#preview-frame` without granting `allow-scripts`, and add `印刷 / PDF` (for XML/ZIP via `contentWindow.print()`) / `PDFを保存` (for PDF direct download) to the right of `署名・詳細`.

## [sorane-gov-xml 0.8.0] - 2026-12-23

- **Added & Changed (`sorane-gov-xml` `v0.8.0` — Wave A: Existing-Format Depth & Block Parity):**
  - `jma`: Extract `<Body>` details for earthquakes (`<Earthquake>` origin/arrival time, hypocenter, coordinates, magnitude), seismic intensity (`<Intensity>` max intensity and `各地の震度` table), tsunami (`<Tsunami>` forecast/observation table), volcano (`<VolcanoInfo>` table), and typhoon/weather (`<TyphoonNamePart>` / `<CenterPart>` / `<WindPart>`).
  - `myna`: Extract HL7 CDA referral recipient (`<informationRecipient>`), encounter period (`<encompassingEncounter>`), and `<structuredBody>/<section>` narrative summaries (`診療記載セクション (CDA Section)` table) for referral letters and discharge summaries.
  - `etax` / `deduction_cert`: Expand form labels for corporate tax schedules, consumption tax appendix forms, qualified invoice registration/cancellation (`KSH010`/`KSH020`), eLTAX (`R0102AA020`, `R0504AA020`, `R0531AA010`), and recent `TEG*` forms (`TEG110`, `TEG409`, `TEG823`, `TEG841`, `TEG914`).
  - `mark_adapter`: Emit `doc.package_entries` as `FenceBlock::Table` (`同梱ファイル一覧`) in `gov_document_to_blocks` for parity with `to_markdown()` / `to_html()`.
- **Added (`sorane-gov-xml` `v0.8.0` — Wave B: New Pure-Rust XML Format Handlers):**
  - Added 7 `DocKind` variants: `SecurityAdvisoryXml`, `AcademicPublicationXml`, `WebFeedXml`, `BimIfcXml`, `DataCatalogXml`, `AuthPolicyXml`, and `OfficeXml`.
  - `formats/security_xml.rs`: CycloneDX XML, SPDX RDF/XML, JVN iPedia RDF/XML, and OVAL / XCCDF / SCAP XML (`cyclonedx-xml`, `spdx-xml`, `jvn-xml`, `scap-xml`, `oval-xml`, `xccdf-xml`).
  - `formats/publishing_xml.rs`: JATS/BITS, EPUB OPF/NCX, TEI P5 (`jats-xml`, `epub-opf`, `tei-xml`), and unified RSS 2.0 / Atom 1.0 / RSS 1.0 RDF feeds (`rss-xml`, `atom-xml`) with explicit precedence guards preserving JMA Atom feeds and security RDF/XML.
  - `formats/enterprise_xml.rs`: buildingSMART IFCXML (`ifc-xml`, `ifcxml`), DCAT RDF/XML (`dcat-xml`), SAML 2.0 metadata / XACML policy (`saml-xml`, `xacml-xml`), and OOXML / ODF XML (`ooxml-xml`, `odf-xml`).
  - Registered in `FormatRegistry::builtin()` (priorities `310..=370`) and `SUPPORTED_FENCE_LANGUAGES` using non-colliding `-xml` tags (never shadowing `sorane-mark` built-ins such as `cyclonedx`, `dcat`, `gpx`, or `egov-law`).
- **Added (`sorane-gov-xml` `v0.8.0` — Wave C: `infer_xml_view` Starter Generator):**
  - `formats/xml_view.rs`: Re-exported `infer_xml_view` and `infer_xml_view_with_options` to derive a validated v2 `XmlViewDefinition` (root/namespace matchers, `jp-era-date`/`compact-date`/`jpy`/`comma-int` format inference, and repeating sibling `table` entries) from a sample XML document.

## [sorane-gov-xml 0.7.1] - 2026-12-23

- **Fixed (`sorane-gov-xml` `v0.7.1`):**
  - `jma`: Extract `<Head><InfoType>` (`情報形態`) and `<Head><InfoKind>` (`情報種別`) into `GovDocument::metadata`.
  - `mark_adapter`: Emit `doc.fields` as `FenceBlock::Table` (`caption: Some("XML 項目")`, headers `["項目パス", "値"]`, capped at 200 rows with a trailing truncation note paragraph) inside `gov_document_to_blocks` so `FenceBlockDocument` matches `to_markdown()` / `to_html()` (e.g. e-Tax `<IT><ZEIMUSHO>`).

## [0.11.0] - 2026-12-23

- **Added (`sorane-mark` `v0.11.0` — Phase M1: Public Document IR, Rich Fence Blocks & Unified Capabilities):**
  - Public whole-document IR (`src/document_ir.rs`): `parse_document`, `parse_document_with_extensions`, `DocumentIr`, `DocumentBlock`, `DocumentInline`, `ByteRange` exposing resolved headings (including `auto_references_heading`), standalone display math (`MathBlock`), merged-cell tables, callouts/containers, cross-references, citations, footnotes, CriticMarkup substitution pairs, and original UTF-8 byte ranges.
  - Enriched `FenceBlock` / `FenceInline` IR: `FenceTableCell` (`align`, `width_hint`, `role`, `tone`, `plain()`), `FenceInline` (`Underline`, `Superscript`, `Subscript`, `Ruby`, `Math`, `Anchor`), `FenceBlock::Chart(Box<ChartSpec>)`, `parse_chart_spec`, `parse_svg_dimensions`, and fixed `collect_raw_text` text-duplication bug.
  - Unified fence capability contract: `FenceDocumentMode` (`SourceCode` / `StructuredBlocks` / `Visual`), `FenceCapabilities` (`Clone`, `Cow<'static, str>`, `preferred_document_mode`, `supports_layout_attr`, `supports_table_attr`, `is_extension`, `FenceCapabilities::extension()`), `FenceRenderer::capabilities()` / `render_blocks()`, and `RenderExtensions::fence_capabilities()` / `render_fence_blocks()`.
- **Added & Changed (`sorane-mark` `v0.11.0` — Phase M2: Marp Slides, Security Blocks, SDO Linter & `xml2rfc v3`):**
  - Marp-compatible `SlideDeckIr` (`src/slides.rs`): `parse_slide_deck`, `parse_slide_deck_with_extensions`, `SlideDeckIr`, `SlideIr`, `SlideDirectives` (sticky vs `_`-prefixed local directives), `SlideBackgroundImage` (`![bg ...]`), speaker notes (`<!-- ... -->` and `:::notes`), `SlideLayoutKind`, and structured `SlideVisualBlock` (`cards`, `columns`, `steps`, `kpi`, `roadmap`, `timeline`, `compare`, `sheet`) with exact `ByteRange` spans.
  - Security authoring (`src/security.rs`): `calculate_cvss` (v3.0 / v3.1 / v4.0 base score & severity), `defang_ioc` (idempotent URL/IPv4/domain/email defanging wired into `:::ioc`), `parse_iso_timestamp_sort_key` (automatic chronological sorting in `:::timeline`), `collect_document_findings` (automatic `:::finding-summary` aggregation), and automatic CVSS enrichment in `finding` / `vuln` spec cards.
  - Unified `incident` / `postmortem` card + `events:` rendering, `tag=` filtering on `openapi` and `asyncapi` (both operations and channels), pure CSS `[data-spec-id]` overlay on `browser html annotate=true`, `check_ui_spec_cross_references`, SDO normative linter (`lint_standards`: RFC 2119/8174, ISO/IEC Directives Part 2, ISO 10241-1 `terms`, ABNF/CDDL undefined rules) + `LintProfile::Standards` + `ui-spec-crossref` rule, and RFC 7991 `export_xml2rfc_v3` (`<rfc version="3">`).
- **Added (`sorane-gov-xml` `v0.7.0` — Part B Geospatial, DEM, PLATEAU, LandXML & Typed Business IRs):**
  - Shared vector IR (`geo_ir.rs`): `GeoCoord`, `GeoBounds`, `GeoGeometry`, `GeoFeature`, `GeoDataset` (`to_svg`, `to_gov_document`), plus two-pass cross-file `merge_fgd_gml_files`, `<OrientableCurve orientation="-">` reversal, `<Ring>`/`<curveMember>` stitching, `parse_fgd_gml`, and `parse_fgd_zip`.
  - Streaming GSI DEM multi-tile merger (`formats/gsi_dem.rs`): `MAX_DEM_TILES = 128`, `DemGrid`, `DemMergeOptions`, `DemTileMeta`, `parse_dem_tile`, `merge_dem_tiles`, `merge_dem_zip`, and hypsometric SVG output.
  - PLATEAU / CityGML typed building IR (`formats/plateau_citygml.rs`): `PlateauFloodRisk`, `PlateauBuilding`, `PlateauCityModel`, `parse_plateau_citygml`, and isometric pseudo-3D `render_isometric_svg`.
  - J-LandXML geometric IR (`formats/landxml.rs`): `LandXmlModel`, clothoid `<Spiral>` Euler sampling (also wired into `inspect_parsed` SVG preview), `<StaEquation>` `resolve_station()`, `<CrossSects>` 3D projection, and TIN 3D mesh extraction.
  - Typed business IRs & multilingual clinical support: `EtaxTypedDocument` / `parse_etax_typed` (e-Tax/eLTAX filings and NTA deduction certificates), `JpPintInvoice` / `parse_jp_pint_invoice` / `build_jp_pint_invoice_xml` round-trip writer, `EdinetFinancialPackage` / `parse_edinet_package_files` / `parse_edinet_zip` (`manifest_PublicDoc.xml` merge + presentation/label linkbase statement rows), and `Locale::{Ja, En}` + FHIR JSON + HL7 v2.x + XML/JSON signature inspection (`inspect_with_locale`, `inspect_fhir_with_options`).
  - `GovXmlFenceRenderer` now implements `FenceRenderer::capabilities()` and `render_blocks()` (including `with_require_preview`, `layout=diagram`, and `table=true` SVG + table output).

## [sorane-gov-xml 0.6.1] - 2026-12-23

- **Added & Fixed (`sorane-gov-xml` `v0.6.1` — `soraneDocs` Integration Part A):**
  - `moj_map`: Support `<zmn:GM_PointRef.point idref="..."/>` in addition to `<GM_PointRef>` inside `extract_curve_points`.
  - `myna`: Recognize `<受診年月>` and `<支払った医療費の額>` in MynaPortal medical expense notices (`<医療費通知情報>`) and output `明細件数` and `合計支払医療費` summary metadata (with explicit-total tag fallback).
  - `etax` / `eltax`: Replace substring sniffing with strict root element and root namespace detection (`sniff_root_tag_and_ns`), preventing false positives from unused `xmlns:*` declarations or URLs in text.
  - `edinet-xbrl` / iXBRL: Preserve original element QName and XBRL/iXBRL attributes (`contextRef`, `unitRef`, `decimals`, `precision`, `scale`, `sign`, `format`, `continuedAt`) in appended columns (`要素名 (QName)`, `XBRL属性`) of `"財務・開示項目一覧"` while keeping existing columns unchanged.
  - Unified inspect + verify: Added `InspectOptions`, `VerifyOptions`, `SignatureVerificationSummary`, `inspect_with_inspect_options`, and `inspect_zip_with_inspect_options` to verify XMLDSig/XAdES signatures, match built-in JP CA presets (`jp-public-documents` / `jp-moj-crca` / `jp-jpki-sign`), resolve certificate chains and revocation evidence in a single pass, and surface verification badges across Markdown, HTML, and summary SVGs.
- **Changed (`sorane-gov-xml` `v0.6.1` — SVG & Viewer Legibility):**
  - Unified `SVG_FONT_SANS` / `SVG_FONT_MONO` with `text-rendering="geometricPrecision"` and `shape-rendering="geometricPrecision"` across `geo_svg` and all 8 SVG emitters.
  - Added `#display-settings` (`#override-xslt-fonts` default ON and `#preview-zoom` 85%–150%) and separated `verificationSkipped` from `verificationError` for >4 MiB XML in `viewer.html`.

## [0.10.4] - 2026-12-23

- **Added (`sorane-gov-xml` `v0.6.0` — Wave 1 & Wave 2 Official Format Expansion):**
  - Inline XBRL (iXBRL 2013/2008 XHTML) support in `edinet-xbrl` (`ix:header`/`ix:resources`, `ix:nonNumeric`/`ix:nonFraction`, `ix:exclude`, `ix:continuation`, `scale`/`sign`/`format`, ZIP `.htm`/`.html` sniffing, `ixbrl` fence tag).
  - Additional JP PINT / Peppol BIS / UBL 2.1 documents (`Order`, `OrderResponse`, `OrderResponseSimple`, `DespatchAdvice`, `ReceiptAdvice`, `ApplicationResponse` / MLR, qualified invoice `T`+13 registration number, `peppol-ubl`/`ubl-xml` fences).
  - Expanded NTA electronic deduction certificates (`TEG104`–`TEG109`, `TEG200`/`TEG204`, `TEG300`, `TEG407`–`TEG408`, `TEG700`, `TEG821`/`TEG822`) and e-Tax/eLTAX form-name resolution.
  - PMDA electronic package insert XML (`DocKind::PmdaPackageInsert`, `pmda-packins`, prescription drugs & medical devices, deduplicated clinical sections, `pmda-xml`/`packins-xml` fences).
  - GSI Fundamental Geospatial Data (`FGD`, `DKGD`, `DKGNI`) and MLIT KSJ GML (`DocKind::GsiGml`, `gsi-gml`, DEM nodata-filtered elevation stats, `xlink:href` resolution, projected CRS detection & metric scale bar, North-up SVG preview).
  - MLIT PLATEAU / CityGML 2.0 & 3.0 (`DocKind::PlateauCityGml`, `plateau-citygml`, i-UR `uro:`/`urf:` & `BuildingDetailAttribute`, `lod0MultiSurface` & largest horizontal LOD1/LOD2 ring fallback, height-shaded North-up SVG footprint map).
  - MLIT i-Construction J-LandXML / LandXML 1.2 (`DocKind::LandXml`, `landxml`, alignments with circular `<Center>`/`rot` arc interpolation, TIN surfaces, `linearUnit` scale bar, North-up SVG plan view).
  - MLIT geotechnical borehole columnar log XML (`DocKind::BoringLog`, `boring-log`, strata & SPT N-values table and SVG columnar diagram, `boring-xml`/`kunijiban` fences).
  - KML 2.2 / GPX 1.1 geospatial XML (`DocKind::GeoXml`, `kml-gpx`, North-up SVG preview, `kml`/`kml-xml`/`gpx-xml` fences without shadowing `sorane-mark`'s built-in `gpx` fence).
  - OASIS CAP 1.2/1.1 alert (with area polygon SVG & `cap-xml` fence), JMA Disaster Atom feeds, and ISO 20022 `pacs.008` interbank credit transfers.
- **Added (`sorane-gov-xml` `v0.6.0` — `soraneDocs` Integration APIs & Canonical Trust Anchors):**
  - Moved the 12 official DER CA certificates (GPKI JGCA 2023/OSCA, LGPKI R2, MOJ CRCA 2022–2026, JPKI 2019/2023) to `crates/sorane-gov-xml/assets/trust_anchors/` and exposed the `trust_anchors` Rust API (`all_trust_presets`, `jp_public_document_anchors`, `jp_public_document_intermediates`, `moj_commercial_registration_anchors`, `jpki_signing_anchors`, `jp_public_document_anchor_ders`, `jp_public_document_intermediate_ders`).
  - Added `inspect_with_options` (on crate root, `formats`, and `FormatRegistry`), `inspect_zip_with_registry_and_options`, crate-root re-exports for `inspect_zip*`, and propagated the first `preview_svg` from ZIP archives.
  - Raised `viewer.html` XML size limit from 4 MiB to 16 MiB (skipping signature verification gracefully above 4 MiB while still rendering previews), added `.gml`/`.landxml`/`.kml` support to ZIP inspection and viewer file pickers, tightened CALS/EC markers to prevent false positives on LandXML/GML, and expanded `SUPPORTED_FENCE_LANGUAGES` to 43 tags.

## [0.10.3] - 2026-12-23

- **Added (公文書ビューア and `sorane-gov-xml` v0.5.0):** Local previews and signature reports for XML, XTX, e-Gov ZIP downloads, and PDF in a single offline `viewer.html`. The viewer can check e-Gov cover XML signatures and detached attachment digests in nested downloads, includes GPKI and LGPKI public trust anchors, and shows signer certificate attributes. Download the HTML from GitHub Releases or the `@sorane/gov-xml` npm package.

## [0.10.2] - 2026-12-22

- **Added (`sorane-gov-xml` `v0.4.0` — Offline XMLDSig Signature Verification, #101):** Added the `signature-verification` feature, `verify_xml_signatures`, CLI `sorane-gov-xml verify <file.xml>`, and `@sorane/gov-xml` Wasm `verifyXmlSignaturesJson` supporting RSA-SHA256, C14N 1.0/1.1, Exclusive C14N, and enveloped-signature transforms while reporting signer trust separately (`not_evaluated`).
- **Added (`sorane-gov-xml` `v0.4.0` — Certificate Path Validation, XAdES Binding & Offline Revocation Evidence, #103):** Added `CertificateValidator`, `CertificateValidationOptions`, and `verify_xml_signatures_with_trust` using explicit local DER/PEM trust anchors and intermediates (no system root store or remote fetches), XAdES `SigningCertificateV2` digest binding (`xades_signer_certificate`), offline CRL & OCSP revocation evidence checks (`--trust-anchor`, `--intermediate`, `--crl`, `--ocsp`, `--at`, `--require-revocation`), and `@sorane/gov-xml` Wasm `verifyXmlSignaturesJson(input, { trust })` (`verify_xml_signatures_with_trust_json`).
- **Added (`sorane-gov-xml` `v0.4.0` — XSLT 1.0 Extensions, MOJ Cadastral Map SVG, EDINET XBRL & Printable HTML, #102):** Added pure-Rust XSLT 1.0 `document('')`, bounded relative `document(uri)`, and `exsl:node-set()` / `msxsl:node-set()` / `xalan:nodeset()` backed by bounded immutable `OwnedDoc`/`OwnedNode`; `DocKind::MojCadastralMap` (`moj-map` / `chizu-xml`) with planar shoelace parcel areas and North-up SVG boundary preview (`GovDocument::preview_svg`); `DocKind::EdinetXbrl` (`edinet-xbrl` / `xbrl-xml`); `DEFAULT_PRINT_CSS`, `GovDocument::to_printable_html()`, CLI `inspect --print-html`, and `sorane-typeset` XML/ZIP-to-PDF pipeline tests.
- **Added (`@sorane/gov-xml` `v0.4.0` — Wasm Printable HTML Parity):** Exported `inspectXmlPrintableHtml` and `inspectXmlWithViewsPrintableHtml` across both `full` and `compact` variants (`loader.mjs`, `loader.d.mts`, `wasm/README.md`), with CLI `--print-html` parity assertions in `scripts/test-gov-xml-wasm.mjs` and updated export contract checks in `scripts/test-wasm-package-meta.mjs`.
- **Added & Changed (Docs, Showcase & CI/Release Maintenance, #99, #100):** Added comprehensive `docs/gov-xml-guide.md`, runnable `examples/gov-xml-showcase.md`, cross-links across `README.md`/`docs/`/`examples/`, and regenerated `docs/llms.txt`; upgraded GitHub Actions workflows to Node 24-native pinned SHAs and Node.js 26 Active LTS; added `Swatinem/rust-cache` and `wasm-bindgen-cli` caching to `.github/workflows/release.yml`; and fixed `--no-default-features` test warnings.

## [0.10.1] - 2026-12-22

- **Fixed (`sorane-mark` — Config-Aware Extension Fence Caching, #95, #97):** Added defaulted `FenceRenderer::cache_key(&self, ctx)` (returns `None` by default so unkeyed closures and opaque custom renderers bypass `FenceCache` instead of serving stale HTML) and updated `RenderExtensions::resolve` to resolve stage-by-stage (`before` / built-in / `after`) with per-renderer cache keys while preserving built-in fence caching.
- **Added (`sorane-gov-xml` `v0.3.0` — Expanded Official Formats, #92):** Added `DocKind::EgovLaw` (e-Gov standard Japanese law XML, using fence tags `egov-law-xml`/`law-xml` without shadowing `sorane-mark`'s built-in `egov-law` fence), `DocKind::FhirDocument` (HL7 FHIR R4 / JP Core XML), `DocKind::Iso20022` (ISO 20022 / Zengin EDI ZEDI), expanded NTA tax deduction certificates & payment reports (`TEG911`/`TEG913`/`HSZ361`/`HSZ401`/`HSZ831`/`HSZ841`), and enhanced MynaPortal HL7 CDA electronic prescription extraction.
- **Added (`sorane-gov-xml` `v0.3.0` — Real-World XSLT 1.0 & PDF Pipeline Tests, #96):** Added `XVal::Rtf`, `elem_attrs` forwarding across `CallTemplate`/`ForEach`, `xsl:apply-imports` precedence tracking, extended `xsl:number` (`value`, `from`, `level="multiple"`, Roman numerals, affixes), XSLT introspection functions (`system-property()`, `function-available()`, `element-available()`), and `sorane-gov-xml` → `sorane-typeset` PDF pipeline tests (`crates/sorane-typeset/tests/gov_xml_pdf_pipeline.rs`).
- **Added (`sorane-gov-xml` `v0.3.0` — `soraneDocs` Upstream Integration APIs, #93, #94, #95, #97):** Exposed `looks_like_xml`, `sniff_head`, `DoctypePolicy` (`StripExternal` / `RejectAll`, both keeping `allow_dtd = false`), `XmlParseOptions`, `parse_xml_with_options`, and `PreparedXml::{from_bytes_with_options, parse_with_options}` at crate root (`default-features = false` compatible); added `FieldEntry::source_path`, `canonical_element_path`, `Serialize` on `xml_view` types, `XmlViewMatch`, `XmlViewDefinition::{matches_xml, inspect_xml}`, `match_xml_views*`, and `FormatRegistry::match_views*`; and added `FormatRegistry::config_fingerprint` (pure-Rust SHA-256) wired into `GovXmlFenceRenderer::cache_key` (opting out for `layout=form` with external `resolver`/`engine`).
- **Added (`@sorane/gov-xml` `v0.3.0` — Wasm API Parity):** Exported `listFormatsJson`, `validateViewJson`, `matchViewsJson`, `renderXmlWithXslWithViewsJson`, and `renderPackageWithViewsJson` (with `loader.d.mts`, `wasm/README.md`, contract checks in `scripts/test-wasm-package-meta.mjs`, and E2E parity assertions in `scripts/test-gov-xml-wasm.mjs`).

## [sorane-gov-xml 0.2.1] - 2026-12-22

- **Fixed (XML Encoding Sniffing & Detection):** Recognized UTF-16LE/BE (both BOM and BOM-less `<?`) in `looks_like_xml`, `decode_xml_bytes`, and `sniff_head`, fixed `decode_xml_bytes` ordering so ISO-2022-JP escape detection runs before UTF-8 validation, handled declared encodings and ISO-2022-JP in `sniff_head`, and prevented `SHIFT_JIS` fallback when a multi-byte UTF-8 character straddles the sniff boundary (`src/xml_util.rs`).
- **Fixed & Changed (CLI Registry Wiring & Doctests):** Extracted shared `build_registry` helper in `sorane-gov-xml` CLI, wired repeatable `--view` / `--views-dir` flags into `render` (via `render_xml_with_xsl_with_registry` / `render_official_package_with_registry`), and added runnable feature-independent crate-level doctests in `src/lib.rs`.
- **Changed (Quality Hardening, #90):** Synced Wasm `loader.d.mts` & `wasm/README.md` with export parity checks (`scripts/test-gov-xml-wasm.mjs`); switched all built-in handlers to single-pass `inspect_parsed(&ParsedXml)` with registry-aware ZIP/package renderers (`egov::inspect_zip_with_registry`, `render_xml_with_xsl_with_registry`, `render_official_package_with_registry`); added `fuzz/fuzz_targets/gov_xml.rs`; hardened XSLT HTML/CSS sanitization in `src/sandbox.rs` (`tests/xslt_sandbox_hardening.rs`); and added `schemas/xml-view.schema.json` plus CLI `validate-view` and `list-formats` commands.

## [sorane-gov-xml 0.2.0] - 2026-12-22

- **Added (`FormatRegistry` & `XmlFormatHandler`):** Priority-ordered format handler registry unifying all 13 built-in Japanese official XML readers, custom Rust handlers, and declarative JSON view definitions under a single dispatch pipeline (`register_view`, `register_view_json`, `register_views_json_str`, `register_views_dir`), wired through `formats::detect_kind`/`inspect`, `GovXmlFenceRenderer::with_registry`, CLI (`--view` / `--views-dir`), and Wasm (`inspectXmlWithViewsJson`/`Markdown`/`Html`) (#88).
- **Added (`xml_view` v2 & Shared Helpers):** Backwards-compatible `xml_view` schema v2 supporting flexible matchers (`names`, `namespace_prefix`, `stylesheet_contains`, `any_elements`), `kind: "table"` sections, `code_map` lookups, built-in formatters (`jp-era-date`, `compact-date`, `jpy`, `comma-int`), `title_path`, `include_unmapped_fields`, dynamic `fence_languages`, and stylesheet preservation; added single-pass `PreparedXml` / `ParsedXml` and consolidated date, currency, leaf-collection, and repeating-table helpers in `xml_util.rs` (#88).
- **Changed (`DocKind`, `GovDocument`, & `generic.rs`):** Marked `DocKind` `#[non_exhaustive]`, added optional `GovDocument::format_id`, upgraded `generic.rs` to auto-infer titles, metadata, compact/era dates, and repeating sibling tables, and added fixture-driven tests (`tests/fixtures/`, `tests/registry_and_views.rs`) (#88).
- **Note (Initial crates.io release `sorane-gov-xml v0.1.0`):** Included crates.io packaging metadata and `publish.yml` Trusted Publishing support (#86) plus the zero-dependency pure-Rust X.509 DER/ASN.1 certificate metadata parser, NTA electronic tax deduction certificates (`TEG800`–`TEG912`, `HSZ941`), and MOJ online registration & deposit XML support (#87).

## [0.10.0] - 2026-12-21

- **Added (`sorane-gov-xml` `v0.1.0` & `@sorane/gov-xml` — Japanese Official XML Reader & Pure-Rust XSLT 1.0 Engine):** New clean-room (`MIT OR Apache-2.0`, `#![forbid(unsafe_code)]`, zero extra crates.io dependencies) workspace crate (`crates/sorane-gov-xml`), standalone `sorane-gov-xml` CLI, `@sorane/gov-xml` (`full` / `compact`) WebAssembly package, optional `sorane-mark` `FenceRenderer` adapter (`GovXmlFenceRenderer`), bounded CP932/nested-ZIP e-Gov package reader, pure-Rust XSLT 1.0 / XPath 1.0 engine (`xsl:attribute-set`, `xsl:strip-space`/`xsl:preserve-space`, `xsl:output` doctype handling, `xsl:key`, `xsl:number`, `xsl:decimal-format`, `following::`/`preceding::`, `id()`/`lang()`, prolog-only `<?xml-stylesheet?>`), and Quirks-Mode-preserving HTML sanitizer (#82, #84).
- **Added (`sorane-mark` & `sorane-typeset` `v0.3.0` — Incident Reporting, STIX Views, Checked Publication & Typesetting Profiles):** Incident reporting and STIX publication views with standalone print stylesheet switching (#75, #78), checked document publication and layout diagnostics (`sorane-typeset` layout verification and publication audits) (#81), and shared Japanese typesetting profiles surfacing page diagnostics across `sorane-render`, `sorane-typeset`, and `sorane-preview` (#83).
- **Changed (`sorane-typeset` `v0.3.0` — Japanese Vertical Composition & Legislative Papers):** Improved Japanese vertical line composition, upright short digit runs, balanced vertical paragraph breaks, full-width vertical punctuation, merged amendment tables, five-page Japanese bill reflow checks, and generating five legislative papers from one manuscript (#76, #77, #79, #80).
- **Changed (Release & CI):** Bundled `sorane-gov-xml` CLI binaries and `@sorane/gov-xml` npm/Wasm packages in `.github/workflows/release.yml`, added `sorane-gov-xml` lint/test/Wasm E2E/Windows/path-leak coverage in `.github/workflows/ci.yml`, and cleaned up default-features clippy warnings in `tests/v06_typed_refs_and_spec_graph.rs` (#84).

## [0.9.0] - 2026-12-20

- **Added (`sorane-typeset` `v0.2.0` — CSS Counter Styles, `target-text()`, Horizontal Ruby):** CSS Counter Styles Level 3 (`@counter-style` in `crates/sorane-typeset/src/counter_style.rs` supporting `cyclic`, `fixed`, `symbolic`, `alphabetic`, `numeric`, `additive`, and `extends` systems, `range`/`pad`/`negative`/`prefix`/`suffix`/`fallback`, and Japanese built-ins `hiragana`/`katakana`/`hiragana-iroha`/`katakana-iroha`, wired into `counter()`, `counters()`, `target-counter()`, `@page` margin boxes, `string-set`, and `list-style-type` with dynamic marker width); multi-pass `target-text(target [, content | before | after | first-letter])` cross-references with anchor-text convergence; and horizontal 2-tier ruby (`<ruby><rb>…</rb><rt>…</rt></ruby>` with `ruby-position: over | under`, `ruby-align: start | center | space-around | space-between`, `<rp>` suppression, mono-ruby pairs, and `tests/phase15_counter_style_target_text_hruby.rs`) (#73).
- **Added (`sorane-mark` & `sorane-typeset` — Front Matter Typography, Cover Page, Hanging Indent):** Wired `soraneDocs` front matter typography, page grid, cover, and `design_system` (`gov`/`academic`/`book`/`common`) keys (`font_family`, `east_asian_font`, `font_size`, `line_height`, `page_grid`, `indent_paragraphs`, `hanging_indent`, `cover_page`, `design_system`) into `StandaloneOptions`, `ProjectConfig`, JSON schema (`schemas/sorane-mark.toml.schema.json`), standalone/print `@page cover` CSS, and `sorane-typeset` CLI metadata application, plus negative `first_line_indent_pt` hanging-indent layout in horizontal and vertical flows (#72).
- **Added (`sorane-typeset` — JLREQ, GCPM Running Elements, Scoped CSS Counters):** JLREQ §3.1.5 line-start opening bracket half-width kerning (vertical & horizontal), JLREQ §3.3 vertical jukugo ruby overhang rules, GCPM `position: running(<ident>)` + `content: element(<ident> [, policy])` with `first`/`start`/`last`/`first-except` policies, scoped CSS Counters (`counter-reset`/`counter-set`/`counter-increment`, `list-style: none`), and `tests/phase14_jlreq_gcpm_counters.rs` (#71).
- **Added (`sorane-typeset` — OpenType `MATH` v1.0 & Modularization):** Pure Rust OpenType `MATH` v1.0 table parser (`MathConstants`, `italicsCorrection`, `topAccentAttachment`, `MathVariants` via `skrifa`), modularized `math/`, `style/`, and `layout/horizontal/` submodules, and `tests/phase13_opentype_math.rs` (#70, #71).
- **Changed (Release & CI):** Enforced `--remap-path-prefix` and binary path-leak checks in release workflows (#69).

## [0.8.0] - 2026-12-20

- **Added (`sorane-typeset` workspace crate):** Pure Rust CSS Paged Media typesetting and PDF engine (`crates/sorane-typeset`, `v0.1.0`) with standalone CLI binary (`sorane-typeset`), `wasm32-unknown-unknown` bindings, `@sorane/typeset` full/compact Wasm wrapper and E2E parity tests, modularized layout engine, inline decorations/justification/auto table widths/raster aspect ratio, rounded boxes/styled blocks/spacing controls, multipage container chrome/width/auto-margin centering/exact `break-inside: avoid`, named font families/`@font-face` support/syntax-highlighted code blocks, Pure Rust 2D MathML typesetting engine, deeper vertical JLREQ layout and chrome, Flex image sizing fixes, and Gate 5 PDF audit (`tests/phase12_audit_and_gate5.rs`).
- **Added (Preview & Compatibility):** PDF export in `sorane-preview` (`src/bin/preview/pdf_export.rs`), CSS typesetting spec and conformance fixtures (`docs/css-typesetting-spec.md`, `tests/fixtures/typesetting/`, `tests/typesetting_conformance.rs`), and `soraneDocs` integration gap fixes across `assets/sorane-mark.css`, `src/bibliography.rs`, `src/myst/`, `src/output.rs`, and `sorane-lsp` directives/completions (with `bibliography::list_with_labels` gated behind the `references` feature).
- **Changed (Pure Rust PlantUML):** Replaced the `puml` crate dependency with a pure-Rust PlantUML implementation (`src/fence/plantuml/` including `converters`, `salt`, `specialized`, `style`, and `timing`, plus `tests/plantuml.rs` and `scripts/check-binary-paths.sh`).
- **Changed (Release & CI):** Bundled `sorane-typeset` binaries and `@sorane/typeset` Wasm packages in `.github/workflows/release.yml`, added `sorane-typeset` and Wasm size budget enforcement jobs in `.github/workflows/ci.yml` (`scripts/report-wasm-sizes.mjs`, `scripts/test-wasm-size-report.mjs`), and updated docs and `docs/llms.txt`.
- **Fixed (Tests):** Used `Readme.md` + `readme.markdown` in the batch case-insensitive collision test (`tests/phase1_correctness.rs`) so it runs reliably on case-insensitive filesystems (macOS/Windows).

## [0.7.0] - 2026-12-19

- **Added (Editor ecosystem):** Opt-in source-line mapping (`RenderOptions.emit_source_lines`, `--source-lines`) emitting `data-source-line` attributes on block HTML elements; `sorane-lsp` Semantic Tokens (`textDocument/semanticTokens/full`), CodeLens (`textDocument/codeLens` for policy/entity reference counts and FEEL decision verification), `source.fixAll` / `source.fixAll.soraneMark` code actions, `workspace/executeCommand` (`sorane.fixAll`, `sorane.setProfile`, `sorane.verifyDecisions`, `sorane.specGraph`), custom requests (`sorane/renderPreview`, `sorane/setProfile`, `sorane/listProfiles`, `sorane/specGraph`), and `workspace/didChangeWatchedFiles`; `sorane-preview` SSE (`GET /events`) and workspace-confined editor sync (`POST /sync`, `--editor-sync`, `--workspace`).
- **Added (Schemas & Editor extensions):** Draft 2020-12 JSON Schema generation (`SchemaTarget`, `json_schema`, `sorane-render --schema config|options|lint`) with committed schemas in `schemas/` and parity tests (`tests/schemas.rs`); Zed extension and tasks (`editors/zed/`, `.zed/tasks.json`); VS Code extension with TextMate grammar, bundled schemas, LSP client, and synchronized preview panel (`editors/vscode/`).
- **Added (Typesetting ecosystem):** Opt-in CSS Paged Media HTML/CSS support (`FootnoteMode::InlinePaged` / `--inline-footnotes`, `sectionize` / `--sectionize` with DPUB-ARIA roles and `.sorane-xref`, `:::pagebreak [right|recto|left|verso]`, `:::page landscape|portrait|wide|cover|colophon`, `WritingMode::Vertical`, `StandaloneOptions` page size/margin/spread/target-counter/CSS layer/external stylesheet/title-page options with strict CSS value sanitization).
- **Added (Vivliostyle & Typst export):** Multi-chapter Vivliostyle / W3C Web Publication export (`PublicationConfig`, `[publication]` in `sorane-mark.toml`, `generate_webpub_manifest`, `generate_vivliostyle_config`, `generate_toc_html`, `build_shared_publication_css`, `--vivliostyle` / `--webpub --out-dir`); pure-Rust zero-dependency Typst exporter (`TypstExportOptions`, `export_typst`, `--typst`, `--typst-paper`, `--no-preamble`).
- **Added (Examples & Docs):** Runnable showcase [examples/typesetting-and-editors.md](examples/typesetting-and-editors.md) and multi-chapter book project [examples/publication-book/](examples/publication-book/sorane-mark.toml), end-to-end sample checks in `tests/docs_validation.rs`, and updated guides and [docs/llms.txt](docs/llms.txt).
- **Added (`soraneDocs` deep integration):** Registry capability queries (`FenceCapabilities`, `FenceOutputKind`, `fence_capabilities`, `is_registered_fence_language`); structured fence block IR (`FenceBlockDocument`, `FenceBlock`, `FenceInline`, `FenceTableCell`, `render_fence_blocks`, `render_fence_blocks_with_theme`); `LintProfile::detect` and opt-in `unresolved-variable` / `unresolved-clause-ref` lint rules; `EditionContainerMode::PreserveAuthoring` (across `RenderOptions`, config, LSP, and schema) and `ResolveOptions.expand_front_matter_vars`; structured `extract_critic_markup` (`CriticChange`, `CriticChangeKind`); host-agnostic `AssetResolver`, `resolve_document_assets`, `is_safe_relative_asset_path`, native confined `FsAssetResolver`, and `discover_project_config`; front matter page-setup mapping (`StandaloneOptions::from_metadata`, `apply_metadata`, `PublicationConfig::apply_metadata`); block-level `source_map` (`DocumentSourceMap`, `SourceBlock`, `SourceBlockKind`); Wasm bindings parity (`fence_capabilities_json`, `render_fence_blocks_json`, `detect_lint_profile`, `extract_critic_markup_json`, `source_map_json`, `export_typst`, `generate_webpub_manifest_json`, `json_schema_json`); and integration tests (`tests/sorane_docs_integration.rs`).

## [0.6.0] - 2026-12-18

- **Added:** Typed specification IR extraction (`extract_specs`, `sorane-mark/specs/v1`, `--extract-specs-json`, Wasm `extract_specs_json`) sharing the document parser, edition selector, and variable expansion pipeline, plus automatic Schema.org JSON-LD embedding in standalone HTML (`StandaloneOptions.embed_json_ld`, `--no-json-ld`).
- **Added:** Typed entity cross-references (`[[law:...]]`, `[[req:...]]`, `[[ctrl:...]]`, `[[op:...]]`, `[[wf:...]]`, `[[rule:...]]`, `[[decision:...]]`, `[[screen:...]]`, `[[dataset:...]]`, `[[threat:...]]`, `[[ref:...]]`, etc.), deterministic HTML anchors, unified cross-document specification dependency graph (`build_spec_graph`, `spec_graph_to_mermaid`, `spec_graph_to_svg`, `--spec-graph-json`/`mermaid`/`svg`, Wasm `build_spec_graph_json`), workspace cross-ref diagnostics, and `sorane-lsp` completion/hover/goto/references/rename for typed entities.
- **Added:** Normative `:::requirement{id=... level=... basis=...}` container directive, `normative-ambiguity` lint rule (enabled as `warning` in `gov-accessible`), pure-Rust FEEL decision-table static verifier & test runner (`verify_decision_tables`, `--verify-decisions-json`, Wasm `verify_decision_tables_json`, linked `test-vectors`), and policy-code previews (`rego` / `opa`, `cedar`) backed by a shared zero-dependency parser.
- **Added:** Government & administrative specification blocks (`form-spec` / `application-form`, `dcat` / `dcat-ap`, `dpia` / `pia`, `ocds` / `open-contracting`), upgraded standalone Print/PDF-UA CSS (`@page` running headers/footers, `@page :first`, `orphans`/`widows`, break-inside rules, print link URLs), Dublin Core meta tags (`dcterms.language`, `dcterms.issued`, `dcterms.modified`), localized skip-link, and new `gov-accessible` lint rules (`redundant-image-alt`, `non-descriptive-heading`, plus opt-in `missing-table-caption`).
- **Added:** Side-by-side `bilingual` / `parallel-text` fenced block with responsive/print-safe CSS (`lang` attributes, segment anchors, translation/duplicate-ID/status audits), semantic specification diff (`diff_specs`, `diff_specs_to_markdown`, `sorane-mark/spec-diff/v1`, `--diff`, `--diff-markdown`, `--fail-on-breaking`, Wasm `diff_specs_json`), and cross-format legal XML conversion & amendment auto-diff (`LawXmlFormat`, `export_law_egov_xml`, `export_law_akoma_ntoso_xml`, `export_law_xml`, `diff_laws_to_amendment`, `--export-law-xml`, `--law-amendment`, Wasm `export_law_xml` & `diff_laws_to_amendment_yaml`).
- **Added:** Updated notation guide (`144` canonical / `197` LSP fence specs), companion CLI/Wasm/syntax documentation, regenerated [docs/llms.txt](docs/llms.txt), end-to-end showcase [examples/v06-semantic-specs.md](examples/v06-semantic-specs.md), and extended CI validation in `tests/docs_validation.rs`.

## [0.5.0] - 2026-12-18

- **Added:** AI-ready Markdown export (`export_ai_markdown`, `--ai-markdown`, Wasm `export_ai_markdown_json`), token estimation (`estimate_tokens`), `llms.txt` / `llms-full.txt` directory generation (`generate_llms_txt`, `generate_llms_full_txt`, `--llms-txt`, `--llms-full-txt`, `[llms]` in `sorane-mark.toml`), `--md-mirrors` static site `.md` mirror emission, and `Accept: text/markdown` content negotiation in `sorane-preview` (`X-Markdown-Tokens`, `Vary: Accept`).
- **Added:** Compliance, legislation, open-data, API workflow, reliability, and AI agent specification fences (`oscal preview`, `csaf` / `csaf-vex preview`, `slsa` / `in-toto` / `intoto preview`, `akoma-ntoso` / `akn preview`, `csvw preview`, `json-ld` / `jsonld preview`, `arazzo preview` with themed SVG workflow diagram via `layout=diagram` and split-Wasm `themed_fence_html`, `openslo preview`, `cloudevents` / `cloudevent preview`, `a2a-card` / `agent-card preview`, `mcp-tools` / `mcp preview`, `aibom` / `ml-bom preview`) with shared parsing/audit helpers, AI plain-text summaries, LSP completions, and split-Wasm parity.
- **Added:** Preset domain lint profiles (`LintProfile`: `gov-accessible`, `agent-skill`, `madr`) across `LintOptions`, `ProjectConfig` (`[lint] profile`), `sorane-render --lint-profile`, `sorane-lsp --lint-profile` / `settings.lint.profile`, and Wasm `lint_json`.
- **Added:** Comprehensive Japanese notation guide ([docs/sorane-mark-guide.md](docs/sorane-mark-guide.md)) covering all 137 registered fence blocks, generated [docs/llms.txt](docs/llms.txt), runnable v0.5 showcase ([examples/v05-machine-readable.md](examples/v05-machine-readable.md)), refreshed `docs/*.md` / `README.md`, and CI + integration test (`tests/docs_validation.rs`) validation of `docs/`, `README.md`, and `examples/`.

## [0.4.1] - 2026-12-17

- **Security:** Hardened SVG and inline CSS validation (`cssparser` property/value checks, blocking processing instructions, SMIL/script elements, non-SVG namespaces, unsafe event/URL attributes, and unbounded `<use>` expansion; added renderer SVG gate); prevented standalone `</style` breakouts; enforced `safe_url` checks on `sheet` images and `annotated-image` fences; added explicit reset overrides in `ProfileConfig` to prevent leaked edition defaults; enabled secret masking by default on `har` (`mask=true`), tightened `jwt`/`jwks` redaction, and bounded unbounded spec table rows; prevented include/variable redaction bypasses in `check_potential_secret` and balanced `:::internal-only` container isolation; added `ProjectConfig` upward discovery boundaries (`.git`, home/`USERPROFILE`, temp), config-directory path confinement, and symlink-safe atomic file/cache writes.
- **Fixed:** Guarded UTF-8/ASCII slicing and integer arithmetic across workspace paths, SVG/JWT/packet/Structurizr/roadmap parsers, and preview `ETag` construction; bounded JSON Schema DAG expansion, JSON Patch ancestor copies/node budgets, GraphQL type depth, include recursion/bytes, inline highlighting & line-number lookups, `charts_rs` theme slots, LSP frame headers/shutdown handling, `VTIMEZONE` RRULE spans, sheet/law recursion depths, and preview cache size/duplicate `Host` checks; fixed `parse_toc_directive` validation, `SelectedBody::original_end`, `amendment` diff spacing, multiline `policy-refs`, `analyze`/`render` heading/footnote alignment, split-Wasm include-fence keying and custom fence error handling, `<sorane-mark>` microtask/theme rendering, preview polling `AbortController`, LSP workspace/URI/CRLF handling, and parser edge cases across domain fences.
- **Performance:** Eliminated quadratic scans in definition lists, RAG chunking, spec modules, SVG double XML parsing, and syntax highlighting; deduplicated invariant dual-theme fence renders; upgraded `fence_cache_key` to 128-bit SHA-256 including crate version and active feature flags; introduced shared batch include caching and incremental LSP cross-file diagnostics.
- **Changed:** Deduplicated core utilities, declarative `FenceRegistry`, spec audit/disclosure helpers, data-driven `LangSpec` syntax highlighting, and shared binary CLI helpers; modularized `sorane-render`, `sorane-preview`, `sorane-lsp`, and core `render` internals; tightened `parse_toc_directive` syntax and rotated `DiskFenceCache` key format (existing stale cache entries are regenerated cleanly).
- **Added:** `Theme::builtin_yaml` (and Wasm `builtin_theme_yaml` / `builtinThemeYaml` single-source presets), new `fences_and_workspace` fuzz target with expanded `render_and_lint` coverage, and comprehensive security, correctness, performance, and regression test suites.

## [0.4.0] - 2026-12-17

- **Added:** `Renderer` builder API (`Renderer`, `RenderedDocument`), parallel incremental batch rendering, and Wasm bundle size reporting (`scripts/report-wasm-sizes.mjs`).
- **Added:** Single-source publishing integration (`ProfileConfig`, `targets`, `preserve-speaker-notes`) across `ProjectConfig`, CLI, linter, `sorane-lsp`, `sorane-preview`, and `<sorane-mark>` Web Component.
- **Added:** Authoring and layout extensions: container directives (`columns`, `cards`, `tabs`, `lead`, `center`), definition lists, code block attributes with expanded syntax highlighters, and `sorane-lsp` refactoring.
- **Added:** Composite `policy-sheet` / `overview-sheet` / `sheet` DSL extensions (`SheetImage`, `SheetCompare`, `SheetCompareSide`, `icon`, `style`, `chart`, `arch`, `arrow_label`) plus `era-timeline` / `policy-timeline` and `annotated-image` / `callout-image` fences with HTML and RAG plain-text output.
- **Fixed:** Guarded UTF-8 character boundaries on container directives in `sorane-preview` and `sorane-lsp`, and fixed macOS release runners with tag asset rebuild support.

## [0.3.0] - 2026-12-16

- **Added:** Single-source policy publishing with target-based content filtering, reusable Markdown includes and variables, policy catalogs and cross-references, overview sheets, and section and TOC directives. RAG export adds JSONL, referenced footnotes, sentence-aware overlap, repeated table headers, and plain-text expansion of structured blocks.
- **Added:** Legal and regular expression domain fences: `amendment` / `law-diff` comparison tables (新旧対照表) with grapheme-level `<ins>`/`<del>` diffs and Japanese `after-first` column ordering; DTD-safe `egov-law preview` / `law-provision preview` XML & YAML/JSON legal provisions with `article=` filtering and hanging-indent typography; and `regex preview` bounded pure-Rust railroad SVG diagrams.
- **Added:** Infrastructure, security, container, and web crawl preview fences: `tfplan preview` / `terraform-plan preview`, `k8s preview` / `kubernetes preview`, `csp preview`, `dns preview` / `zonefile preview`, `dockerfile preview` / `containerfile preview`, `systemd preview` / `systemd-unit preview`, `nginx preview`, `robots preview` / `robots-txt preview`, and `sitemap preview`, with automatic secret masking and static operational/security audits.
- **Added:** Fence language/attribute completion and header hover documentation in `sorane-lsp`, plus [Syntax Quick Reference](docs/syntax-reference.md), detailed domain-fence documentation in [diagrams-and-fences.md](docs/diagrams-and-fences.md), runnable showcase examples in [examples/](examples/README.md), and expanded Playwright transparency verification for `abnf preview` and `regex preview`.
- **Fixed:** Silenced `--no-default-features` `clippy::needless_bool` warning on `is_renderer_enabled` when `typst-preview` is disabled.
- **Added:** `Diagnostic.message` failure details preserved across native renderers, citations, and split Wasm (`SplitFenceValue::Error`); workspace-wide cross-file lint (`lint_workspace`, `broken-relative-link`); safe auto-fixing (`fix_lint`, `sorane-render --fix`); and shared project configuration (`ProjectConfig`, `sorane-mark.toml`, `--config`, `--no-config`) across CLI, preview, and LSP.
- **Added:** Dual light/dark theme support (`Theme::light()`, `Theme::dark()`, `Theme::dual_stylesheet`, `render_with_theme_pair`, `render_standalone_with_theme_pair`), automatic `<picture>` diagram switching with `.sorane-dual-light` / `.sorane-dual-dark` fallback, `<sorane-mark theme="auto|light|dark" highlight>` with `matchMedia` tracking and `@sorane/mark/themes/*` exports, plus `--theme auto|light|dark`, `--theme-light`, and `--theme-dark` in `sorane-render` / `sorane-preview`.
- **Added:** Opt-in, zero-dependency syntax highlighting (`RenderOptions.highlight_code`, `--highlight`) covering Rust, JS/TS, Python, Go, C/C++/Java, Shell, JSON/YAML/TOML, CSS/SCSS, HTML/XML/SVG, SQL, and Diff with `--sm-hl-*` CSS tokens.
- **Added:** Persistent sharded directory cache (`DiskFenceCache`, `--cache-dir`, `--no-cache`) with layered in-memory + disk lookup in `sorane-preview`, `@sorane/mark` package metadata & offline Node lifecycle checks, cross-platform binary & Wasm release workflow (`.github/workflows/release.yml`), deterministic adversarial fuzz/XSS suite (`tests/fuzz_robustness.rs`, `fuzz/`), and zero-dep `render_bench` benchmarks (`benches/render_bench.rs`).
- **Added:** Theme integration for PlantUML diagrams (adapting canvas/node/sequence styling while keeping transparent canvases and respecting explicit `skinparam`, `<style>`, and `!theme` directives), standalone `assets/themes/light.yaml` and `assets/themes/dark.yaml` presets, and `Theme::is_dark()`.
- **Added:** `sorane-preview` theme options (`--theme`, `--theme-tokens-css`, `--theme-tokens-json`), shared `MemoryFenceCache` reuse across `--watch` reloads, and an interactive `Auto` / `Light` / `Dark` / `Grid` preview background switcher.
- **Added:** Multi-file and recursive directory batch rendering in `sorane-render` with `--out-dir`, shared fence caching, and SARIF 2.1.0 lint output (`--lint-sarif`, `sorane_mark::sarif_log`).
- **Added:** Workspace indexing, `workspace/symbol`, cross-file completion/definition/hover navigation, and `textDocument/codeAction` quick fixes in `sorane-lsp`.
- **Changed:** Modularized `fence`, `chart`, and `lsp` internals into focused submodules; added runnable `--no-default-features`-compatible Rustdoc examples across core public APIs; split documentation into [docs/](README.md#documentation) and added Playwright visual transparency verification to CI.

## [0.2.1] - 2026-12-15

- **Changed:** Generated diagrams, charts, maps, canvases, and unauthored browser/window mockups render on transparent canvases by default.
- **Added:** Configurable QR transparency modes (`transparent=none|light|dark`, plus `white` and `black` aliases), preserving an opaque white quiet zone by default (`none`) while allowing transparent light modules (`light`) or transparent dark module cutouts (`dark`).
- **Added:** Host extension hooks (`FenceRenderer`, `FenceCache`, `MemoryFenceCache`, `RenderExtensions`, `fence_cache_key`) and split WebAssembly / `@sorane/mark` Web Component (`<sorane-mark>`).
- **Added:** Section-aware document chunking (`chunk`), edition-filtered/variable-expanded Markdown export (`resolve_markdown`), and standalone printable HTML5 output (`render_standalone`, `standalone_html_from_document`).
- **Added:** Read-only document analysis (`analyze`), publication quality linter (`lint`), and zero-dependency stdio language server (`sorane-lsp`).

## [0.2.0] - 2026-12-14

- **Added:** `BASE_CSS`, `CriticMarkup::Preserve`, and raw SVG fence rendering API (`render_fence` / `fence_html`).
- **Added:** Complete `charts-rs` chart catalog (column, bar, line, area, pie, doughnut, radar, scatter, histogram, heatmap, box plot, waterfall, funnel, sankey, treemap, sunburst, gauge, bullet, candlestick, gantt, timeline, calendar, stat/KPI, chord, tree, graph, polar, parallel, streamgraph, wordcloud) plus source-format dependency/outline diagrams.
- **Added:** OpenTelemetry trace waterfalls, GeoJSON/TopoJSON/GPX maps, iCalendar previews, JSON Canvas diagrams, RDF/SKOS/SHACL tables, ANSI/asciicast terminal snapshots, ABNF railroad diagrams, security/SBOM/API specification previews (`sarif`, `spdx`, `vex`, `cyclonedx`, `asyncapi`, `har`/`http-exchange`, `openapi`, `json-schema`, `gherkin`, `sql-ddl`), and packet/bitfield/config/CI previews.
- **Added:** Front matter variable substitution (`vars`), requirement traceability checks (`check_traceability`), link cards with local QR generation, and standards tables.

## [0.1.0] - 2026-12-13

- **Added:** Initial release of `sorane-mark`, `sorane-render`, `sorane-preview`, and WebAssembly builds with strict YAML/TOML front matter metadata, document editions (`audience`, `manual_profile`), CriticMarkup, MathML, Ruby and emphasis marks, structured data previews, CommonMark 0.31.2 and upstream parser corpus regression runners.
