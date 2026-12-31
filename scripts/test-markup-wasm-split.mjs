// SPDX-License-Identifier: MIT OR Apache-2.0

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const [directory, binary, ...flags] = process.argv.slice(2);
assert.ok(directory && binary && flags.every((flag) => flag === "--browser"),
  "Usage: node scripts/test-markup-wasm-split.mjs SPLIT_DIRECTORY NATIVE_BINARY [--browser]");

const fixtures = new URL("../tests/fixtures/", import.meta.url);
const optionsPath = fileURLToPath(new URL("options.json", fixtures));
const read = (name) => readFileSync(new URL(name, fixtures), "utf8");
const options = read("options.json");
const map = read("compatibility/static-map.md");
const mixed = read("native-fences.md");
const publication = read("compatibility/extended-publication.md");
const staticBlocks = read("compatibility/static-publication-blocks.md");
const data = read("compatibility/data-publication.md");
const references = read("compatibility/linked-data-and-references.md");
const csl = read("compatibility/csl-publication.md");
const semantic = read("compatibility/semantic-publication.md");
const allModules = references + "\n" + mixed + "\n" + map + "\n" + data + "\n" + semantic;
const sample = [
  "\uFEFF---", "title: 分割プレビュー", "id: 9007199254740993", "---", "",
  "## 地図", "", map.replace(/\n$/, ""), "",
  "> ```topojson", '> {"type":"Topology","arcs":[],"objects":{"site":{"type":"Point","coordinates":[139,35]}}}',
  "> ```", "", "```text", "mermaid はここでは原文", "```", "",
].join("\r\n");
const editions = read("compatibility/editions.md");
const academic = read("compatibility/academic.md");
const revisions = read("compatibility/revisions.md");
const dialects = read("compatibility/dialects.md");
const cards = read("compatibility/manual-cards.md");
const mermaidLabels = read("compatibility/mermaid-labels.md");
const incidentReport = [
  "検知記録 [[event:auth-01]]。", "",
  '```incident format=csv layout=diagram table=true lang=ja alt="検知の時系列"',
  "datetime,message,system,id,evidence",
  "2026-12-14T09:14:30+09:00,警報を受信,運用,auth-01,E-01",
  "```", "",
  "```stix preview",
  '{"type":"bundle","objects":[{"type":"domain-name","id":"domain-name--e45d5cdf-279f-4823-8bd5-d5cbd852fc52","value":"login-check.example"}]}',
  "```", "",
].join("\n");
const cases = [
  ["Security incident timeline and STIX", incidentReport],
  ["Front matter variables", read("compatibility/variables.md")],
  ["Docusaurus and Zenn manual", dialects],
  ["Link card and standards lists", cards],
  ["Mermaid labels", mermaidLabels],
  ["Accepted revisions", revisions],
  ["Academic citations", academic],
  ["Author-year citations", academic.replace("ieee", "apa")],
  ["Public handout", editions],
  ["Japanese reference", read("reference-ja.md")],
  ["Structured metadata", read("portable.toml.md")],
  ["All renderer groups", allModules],
  ["Charts, GPX, calendar, and JSON Canvas", data],
  ["RDF graph, bibliography, and terminal screens", references],
  ["CSL-JSON bibliography", csl],
  ["Grammars, specifications, inventory, and RDF shapes", semantic],
  ["Publication links and table merges", read("compatibility/publication.md") + "\n" + map],
  ["Publication directives, notes, and nested tables", publication + "\n::::{note}\n\n" + map + "\n::::\n"],
  ["Static patch and timed transcripts", staticBlocks],
  ["Mermaid SVG with HTML labels", read("compatibility/mermaid-svg-labels.md")],
  ["Nested fences with BOM and CRLF", sample],
  ["Mixed success, error, and unknown", [
    "```mermaid", "unknown diagram", "```", "",
    "```plantuml", "@startuml", "!include example.puml", "@enduml", "```", "",
    "```geojson", '{"type":"Point","coordinates":[200,0]}', "```", "",
    "```json preview", '{"number":9007199254740993}', "```", "",
    "```unknown-engine", "<script>inert</script>", "```", "",
    "```abnf preview", "token = 4*2DIGIT", "```", "",
  ].join("\n")],
];

function nativeJson(source, extra = [], config = optionsPath) {
  const result = spawnSync(binary, ["--json", "--options", config, ...extra, "-"], { input: source, encoding: "utf8" });
  assert.ifError(result.error);
  assert.equal(result.status, 0, result.stderr);
  return result.stdout.trimEnd();
}

const normalizePng = (json) => json.replaceAll(/data:image\/png;base64,[A-Za-z0-9+/=]+/g, "data:image/png;base64,MOCKUP");
function assertDocument(actual, expected, label) {
  actual = normalizePng(actual);
  expected = normalizePng(expected);
  if (actual === expected) return;
  let offset = 0;
  while (offset < actual.length && offset < expected.length && actual[offset] === expected[offset]) offset++;
  assert.fail(`${label} differs at character ${offset}. Actual ${JSON.stringify(actual.slice(offset, offset + 100))}; expected ${JSON.stringify(expected.slice(offset, offset + 100))}`);
}

const loader = await import(pathToFileURL(resolve(directory, "loader.mjs")));
const lite = await import(pathToFileURL(resolve(directory, "lite.mjs")));
{
  const liteSource = "---\naudience: internal\n---\n\n# 案内\n\n{申請|しんせい}。\n\n:::internal-only\n秘密\n:::\n";
  const liteHtml = await lite.renderHtml(liteSource, { audience: "external" });
  assert.ok(liteHtml.includes("<ruby>申請<rt>しんせい</rt></ruby>"), "lite.renderHtml renders ruby");
  assert.ok(!liteHtml.includes("秘密"), "lite.renderHtml enforces audience=external");
  const liteDoc = await lite.render(liteSource, { audience: "external" });
  assert.equal(liteDoc.html, liteHtml, "lite.render matches lite.renderHtml");
  const lightYaml = await lite.builtinThemeYaml("light");
  assert.ok(typeof lightYaml === "string" && lightYaml.includes("name: light"), "lite.builtinThemeYaml");

  const highDoc = await loader.render(liteSource, { audience: "external" });
  assert.equal(highDoc.html, liteHtml, "high-level loader.render matches lite");
  const highLint = await loader.lint(liteSource, { audience: "external" });
  assert.ok(Array.isArray(highLint.issues), "high-level loader.lint returns parsed LintReport");
  const highChunks = await loader.chunks(liteSource, { audience: "external" }, { max_chars: 400 });
  assert.equal(highChunks.audience, "external", "high-level loader.chunks respects audience");
  assert.ok(!JSON.stringify(highChunks).includes("秘密"), "high-level loader.chunks excludes internal-only");
}
const trace = "requirements: [{id: REQ, title: Intake, decisions: ['adr.md#intake'], tests: ['tests.feature#REQ']}]";
const traceTargets = JSON.stringify({ "adr.md": "# Intake {#intake}" });
const traceNative = spawnSync(binary, [
  "--check-traceability", fileURLToPath(new URL("traceability-targets.json", fixtures)), "-",
], { input: trace, encoding: "utf8" });
assert.equal(traceNative.status, 0, traceNative.stderr);
const traceJson = await loader.checkTraceabilityJson(trace, traceTargets);
assert.equal(traceJson, traceNative.stdout.trimEnd());
assert.equal(JSON.parse(traceJson)[0].decisions[0].status, "found");
assert.equal(JSON.parse(traceJson)[0].tests[0].status, "unchecked");
for (const [name, source] of cases) {
  assertDocument(await loader.renderJson(source, options), nativeJson(source), name);
}
assert.match(await loader.renderJson(sample), /"id":9007199254740993/);
const themedSource = [
  "---", "id: 9007199254740993", "---", "", "# 申請", "", "[案内](/guide)", "",
  "```chart", "type: column", "categories: [One]", "series:", "  - First: [1]", "```", "",
].join("\n");
const themeYaml = read("theme.yaml");
const themeTokens = { format: "css", source: read("theme-tokens.css") };
const themeArgs = [
  "--theme", fileURLToPath(new URL("theme.yaml", fixtures)),
  "--theme-tokens-css", fileURLToPath(new URL("theme-tokens.css", fixtures)),
];
const nativeThemed = nativeJson(themedSource, themeArgs);
assert.match(nativeThemed, /"id":9007199254740993/);
const themed = await loader.renderThemedJson(themedSource, themeYaml, themeTokens, options);
const incidentDark = readFileSync(new URL("../assets/themes/dark.yaml", import.meta.url), "utf8");
assertDocument(
  await loader.renderThemedJson(incidentReport, incidentDark, undefined, options),
  nativeJson(incidentReport, ["--theme", "dark"]),
  "Dark incident report",
);
assertDocument(themed, nativeThemed, "themed document with localized chart rendering");
const styled = JSON.parse(themed);
assert.match(styled.stylesheet.css, /--sm-link: #135b90/);
const image = styled.html.match(/data:image\/svg\+xml;base64,([^\"]+)/);
assert.ok(image);
assert.match(Buffer.from(image[1], "base64").toString(), /#135b90/i);
const phaseBSource = [
  "```chart",
  "type: waterfall",
  "steps:",
  "  - { label: Base, value: 10 }",
  "  - { label: Add, value: 5 }",
  "```",
  "",
  "```otel-trace preview",
  "spans:",
  "  - { id: root, service: edge, name: request, start_ms: 0, duration_ms: 25 }",
  "```",
  "",
  "```sarif preview",
  '{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"Scanner"}},"results":[{"ruleId":"R1","message":{"text":"Finding"}}]}]}',
  "```",
  "",
  "```spdx preview",
  '{"spdxVersion":"SPDX-2.3","SPDXID":"SPDXRef-DOCUMENT","name":"app","packages":[{"name":"core","SPDXID":"SPDXRef-core"}]}',
  "```",
  "",
  "```vex preview",
  '{"@context":"https://openvex.dev/ns/v0.2.0","statements":[{"vulnerability":{"name":"CVE-2026-0001"},"status":"not_affected","justification":"component_not_present"}]}',
  "```",
  "",
  "```oscal preview",
  '{"catalog":{"uuid":"11111111-1111-4111-8111-111111111111","metadata":{"title":"Mini Catalog","version":"1.0","oscal-version":"1.1.2"},"controls":[{"id":"ac-1","title":"Policy"}]}}',
  "```",
  "",
  "```csaf preview",
  '{"document":{"category":"csaf_vex","csaf_version":"2.0","title":"Mini Advisory","publisher":{"category":"vendor","name":"Org"},"tracking":{"id":"ADV-1","status":"final","version":"1","current_release_date":"2026-01-01T00:00:00Z"}},"product_tree":{"full_product_names":[{"product_id":"P1","name":"App 1.0"}]},"vulnerabilities":[{"cve":"CVE-2026-0002","product_status":{"known_not_affected":["P1"]},"flags":[{"label":"component_not_present","product_ids":["P1"]}]}]}',
  "```",
  "",
  "```slsa preview",
  '{"_type":"https://in-toto.io/Statement/v1","subject":[{"name":"app","digest":{"sha256":"0123456789abcdef0123456789abcdef"}}],"predicateType":"https://slsa.dev/provenance/v1","predicate":{"buildDefinition":{"buildType":"https://example.org/build","resolvedDependencies":[]},"runDetails":{"builder":{"id":"https://github.com/slsa-framework/builder"}}}}',
  "```",
  "",
  "```akoma-ntoso preview",
  '<akomaNtoso><act name="act"><meta><identification><FRBRWork><FRBRuri value="/akn/jp/act/2026/1"/><FRBRdate date="2026-01-01" name="enacted"/></FRBRWork></identification></meta><preface><p><docTitle>Digital Act</docTitle></p></preface><body><article eId="art_1"><num>Article 1.</num><heading>Scope</heading><paragraph eId="art_1__para_1"><content><p>Applies to digital services.</p></content></paragraph></article></body></act></akomaNtoso>',
  "```",
  "",
  "```csvw preview",
  '{"@context":"http://www.w3.org/ns/csvw","url":"items.csv","tableSchema":{"columns":[{"name":"id","datatype":"string","required":true},{"name":"count","datatype":"integer"}],"primaryKey":"id"}}',
  "```",
  "",
  "```json-ld preview",
  '{"@context":{"dcat":"http://www.w3.org/ns/dcat#","dcterms":"http://purl.org/dc/terms/"},"@id":"https://example.org/cat","@type":"dcat:Catalog","dcterms:title":"Open Data"}',
  "```",
  "",
  "```arazzo preview",
  "arazzo: '1.0.1'\ninfo:\n  title: Mini Flow\n  version: '1.0'\nsourceDescriptions:\n  - name: api\n    url: https://example.org/openapi.json\nworkflows:\n  - workflowId: ping\n    steps:\n      - stepId: s1\n        operationId: api.getHealth",
  "```",
  "",
  "```openslo preview",
  "apiVersion: openslo/v1\nkind: SLO\nmetadata:\n  name: api-availability\nspec:\n  service: api\n  indicator:\n    metadata:\n      name: good-requests\n  objectives:\n    - displayName: 99.9% availability\n      target: 0.999",
  "```",
  "",
  "```cloudevents preview",
  '{"specversion":"1.0","type":"org.example.order.created","source":"/orders","id":"evt-1","subject":"ord-1"}',
  "```",
  "",
  "```a2a-card preview",
  '{"name":"Helper Agent","url":"https://agent.example.org","version":"1.0.0","capabilities":{"streaming":true},"skills":[{"id":"summarize","name":"Summarize","description":"Summarizes docs"}]}',
  "```",
  "",
  "```mcp-tools preview",
  '{"server":{"name":"docs-mcp","version":"1.0.0"},"tools":[{"name":"search_docs","description":"Search documentation","annotations":{"readOnlyHint":true},"inputSchema":{"type":"object","properties":{"query":{"type":"string"}},"required":["query"]}}]}',
  "```",
  "",
  "```aibom preview",
  '{"bomFormat":"CycloneDX","specVersion":"1.6","version":1,"metadata":{"component":{"name":"sorane-embed-v1","type":"machine-learning-model","version":"1.0"}},"components":[{"type":"machine-learning-model","name":"sorane-embed-v1","version":"1.0","licenses":[{"license":{"id":"Apache-2.0"}}],"modelCard":{"modelParameters":{"task":"Embedding"}}}]}',
  "```",
  "",
  "```har preview",
  '{"log":{"version":"1.2","entries":[{"request":{"method":"GET","url":"https://example.org/"},"response":{"status":200,"statusText":"OK"}}]}}',
  "```",
  "",
  '```qr size=200 ec=H caption="Scan" source=full',
  "https://example.org",
  "```",
  "",
  '```mermaid caption="Flow" source=full',
  "flowchart LR",
  "  A --> B",
  "```",
  "",
  "```dot",
  "digraph { a -> b }",
  "```",
  "",
  '```jsoncanvas caption="Board"',
  '{"nodes":[{"id":"n1","type":"text","x":0,"y":0,"width":160,"height":80,"text":"Node"}],"edges":[]}',
  "```",
  "",
  '```arazzo preview layout=diagram caption="Checkout Flow"',
  "arazzo: '1.0.1'\ninfo:\n  title: Diagram Flow\n  version: '1.0'\nsourceDescriptions:\n  - name: shop\n    url: https://example.org/shop.yaml\nworkflows:\n  - workflowId: order\n    steps:\n      - stepId: cart\n        operationId: shop.createCart\n      - stepId: pay\n        operationId: shop.payCart",
  "```",
  "",
].join("\n");
const phaseBRendered = await loader.renderJson(phaseBSource, options);
assertDocument(phaseBRendered, nativeJson(phaseBSource), "Node Phase B blocks");
const phaseBHtml = JSON.parse(phaseBRendered).html;
for (const marker of ["api-availability", "org.example.order.created", "Helper Agent", "search_docs", "sorane-embed-v1"]) {
  assert.ok(phaseBHtml.includes(marker), `Phase B HTML missing rendered marker: ${marker}`);
}
const nativePhaseBThemed = nativeJson(phaseBSource, themeArgs);
const phaseBThemed = await loader.renderThemedJson(phaseBSource, themeYaml, themeTokens, options);
assertDocument(phaseBThemed, nativePhaseBThemed, "Node themed Phase B and diagrams");
const themedSvgs = [...JSON.parse(phaseBThemed).html.matchAll(/data:image\/svg\+xml;base64,([^\"]+)/g)]
  .map((match) => Buffer.from(match[1], "base64").toString().toLowerCase());
assert.ok(themedSvgs.length >= 7);
assert.ok(themedSvgs[0].includes("#135b90"), "themed waterfall should use theme chart color");
assert.ok(themedSvgs[3].includes("#111827"), "themed mermaid should use theme text color");
assert.ok(themedSvgs[4].includes("#135b90") || themedSvgs[4].includes("#111827"), "themed dot should use theme colors");
assert.ok(themedSvgs[5].includes("#111827"), "themed jsoncanvas should use theme text color");
assert.ok(themedSvgs[6].includes("#135b90") || themedSvgs[6].includes("#111827"), "themed arazzo diagram should use theme colors");
const wave2Source = [
  "```chart",
  "type: calendar",
  "title: Releases",
  "days:",
  "  - { date: '2026-01-05', value: 2 }",
  "  - { date: '2026-01-19', value: 8 }",
  "```",
  "",
  "```chart",
  "type: stat",
  "items:",
  "  - { label: Builds, value: 42, delta: 5, sparkline: [30, 35, 42] }",
  "```",
  "",
  "```chart",
  "type: wordcloud",
  "words:",
  "  - { name: Rust, value: 95 }",
  "  - { name: Wasm, value: 75 }",
  "```",
  "",
  "```go-mod-graph",
  "example.com/app@v1.0.0 github.com/pkg/errors@v0.9.1",
  "```",
  "",
  "```sql-ddl diagram",
  "CREATE TABLE orgs (id INT PRIMARY KEY);",
  "CREATE TABLE repos (id INT PRIMARY KEY, org_id INT REFERENCES orgs(id));",
  "```",
  "",
  "```json-mindmap",
  '{"service":"mark","wave":2}',
  "```",
  "",
].join("\n");
const nativeWave2 = nativeJson(wave2Source);
assertDocument(await loader.renderJson(wave2Source, options), nativeWave2, "Node Wave 2 blocks");
const nativeWave2Themed = nativeJson(wave2Source, themeArgs);
const wave2Themed = await loader.renderThemedJson(wave2Source, themeYaml, themeTokens, options);
assertDocument(wave2Themed, nativeWave2Themed, "Node themed Wave 2 blocks");
assert.equal(JSON.parse(wave2Themed).diagnostics.length, 0);
const wave2Svgs = [...JSON.parse(wave2Themed).html.matchAll(/data:image\/svg\+xml;base64,([^\"]+)/g)]
  .map((match) => Buffer.from(match[1], "base64").toString().toLowerCase());
assert.equal(wave2Svgs.length, 6);
assert.ok(wave2Svgs[0].includes("#135b90") || wave2Svgs[0].includes("#111827"), "themed calendar should use theme colors");
assert.ok(wave2Svgs[1].includes("#135b90") && wave2Svgs[1].includes("#111827"), "themed stat should use theme colors");
const wave3Source = [
  "```packet",
  "title: Frame Header",
  "bits: 16",
  "fields:",
  "  - { name: Type, bits: 4 }",
  "  - { name: Flags, bits: 4 }",
  "  - { name: Length, bits: 8 }",
  "```",
  "",
  "```jwt preview",
  "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ3YXNtLXVzZXIiLCJpYXQiOjE3MDQwNjcyMDB9.c2ln",
  "```",
  "",
  "```jwks preview",
  '{"keys":[{"kty":"EC","kid":"ec-1","crv":"P-256","x":"aa","y":"bb","d":"WASM_SECRET_EC_D_VALUE"}]}',
  "```",
  "",
  "```cron preview from=2026-01-01T00:00 count=2",
  "*/30 * * * * /bin/tick",
  "```",
  "",
  "```dotenv preview",
  "API_TOKEN=WASM_SECRET_API_TOKEN",
  "APP_MODE=prod",
  "```",
  "",
  "```prometheus preview",
  "# TYPE jobs_total counter",
  "jobs_total{env=\"prod\"} 7",
  "```",
  "",
  "```json-patch preview",
  '{"target":{"a":1},"patch":[{"op":"replace","path":"/a","value":2}]}',
  "```",
  "",
  "```github-actions preview",
  "on: push\njobs:\n  build:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4",
  "```",
  "",
  "```docker-compose preview",
  "services:\n  api:\n    image: alpine:3.20\n    environment:\n      DB_PASSWORD: WASM_SECRET_DB_PASS",
  "```",
  "",
  "```graphql preview",
  "type Query { health: String! }",
  "```",
  "",
  "```rss preview",
  "<rss version=\"2.0\"><channel><title>Feed</title><item><title>Note</title><description>&lt;p&gt;Clean text&lt;/p&gt;</description></item></channel></rss>",
  "```",
  "",
].join("\n");
const nativeWave3 = nativeJson(wave3Source);
assertDocument(await loader.renderJson(wave3Source, options), nativeWave3, "Node Wave 3 blocks");
const nativeWave3Themed = nativeJson(wave3Source, themeArgs);
const wave3Themed = await loader.renderThemedJson(wave3Source, themeYaml, themeTokens, options);
assertDocument(wave3Themed, nativeWave3Themed, "Node themed Wave 3 blocks");
const wave3Parsed = JSON.parse(wave3Themed);
assert.equal(wave3Parsed.diagnostics.length, 0);
assert.ok(!wave3Parsed.html.includes("WASM_SECRET_EC_D_VALUE"), "JWKS private key leaked in Wasm HTML");
assert.ok(!wave3Parsed.html.includes("WASM_SECRET_API_TOKEN"), ".env token leaked in Wasm HTML");
assert.ok(!wave3Parsed.html.includes("WASM_SECRET_DB_PASS"), "compose password leaked in Wasm HTML");
assert.ok(wave3Parsed.html.includes("2026-01-01 00:30:00 UTC"), "cron deterministic next run missing");
const wave3PacketMatch = wave3Parsed.html.match(/data:image\/svg\+xml;base64,([^\"]+)/);
assert.ok(wave3PacketMatch, "expected packet SVG in Wave 3 output");
const wave3PacketSvg = Buffer.from(wave3PacketMatch[1], "base64").toString().toLowerCase();
assert.ok(wave3PacketSvg.includes("#135b90") && wave3PacketSvg.includes("#111827"), "themed packet SVG missing theme colors");
assert.equal(await loader.fenceHtml("fn main() {}", "rust"), undefined);
assert.match(await loader.fenceHtml("https://example.org", "link"), /href="https:\/\/example\.org"/);
assert.match(await loader.fenceHtml("flowchart LR\nA --> B", "mermaid"), /data:image\/svg\+xml/);
await assert.rejects(loader.fenceHtml("not a graph", "mermaid"), /mermaid fence/);
assert.match(await loader.previewJson("value\n123", "csv"), /123/);
assert.match(await loader.fenceHtml("@@ -1 +1 @@\n-before\n+after\n", "diff preview"), /<ins>\+after<\/ins>/);
await assert.rejects(loader.fenceHtml("WEBVTT\n\n", "vtt preview"), /no subtitle cues/);

const multiDoc = "---\ntitle: 案内\nvars:\n  env: prod\n---\n\n# 概要\n\n{{vars.env}} の確認。\n\n:::internal-only\nSECRET\n:::\n";
const chunks = JSON.parse(await loader.chunksJson(multiDoc));
assert.equal(chunks.chunks.length, 1);
assert.ok(!chunks.chunks[0].text.includes("SECRET"));
const resolved = await loader.resolveMarkdown(multiDoc);
assert.match(resolved, /prod の確認/);
assert.ok(!resolved.includes("SECRET"));
const standalone = await loader.renderStandaloneHtml(multiDoc, undefined, undefined, themeYaml, themeTokens);
assert.match(standalone, /^<!DOCTYPE html>/);
assert.match(standalone, /<script type="application\/ld\+json">/);
assert.match(standalone, /"@context":"https:\/\/schema\.org"/);
assert.match(standalone, /@media print/);
const extractDoc = [
  "---",
  "title: Split Spec Parity",
  "---",
  "",
  "```policy",
  "id: POL-01",
  "title: Digital Intake",
  "```",
  "",
  "```egov-law preview",
  "title: Example Act",
  "articles:",
  "  - num: '1'",
  "    title: Article 1",
  "    text: Scope of digital filing.",
  "```",
  "",
  "```traceability",
  "requirements:",
  "  - id: REQ-01",
  "    title: Acceptance check",
  "```",
  "",
  "```openapi",
  "openapi: '3.0.3'",
  "info:",
  "  title: Intake API",
  "  version: '1.0'",
  "paths:",
  "  /apply:",
  "    post:",
  "      operationId: submitApp",
  "      summary: Submit application",
  "      responses:",
  "        '200': { description: OK }",
  "```",
].join("\n");
const nativeSpecs = spawnSync(binary, ["--extract-specs-json", "-"], {
  input: extractDoc,
  encoding: "utf8",
});
assert.equal(nativeSpecs.status, 0, nativeSpecs.stderr);
const wasmSpecs = await loader.extractSpecsJson(extractDoc);
assert.equal(wasmSpecs, nativeSpecs.stdout.trimEnd());
const parsedSpecs = JSON.parse(wasmSpecs);
assert.equal(parsedSpecs.schema_version, "sorane-mark/specs/v1");
assert.equal(parsedSpecs.summary.total_specs, 4);
assert.equal(parsedSpecs.summary.parsed_specs, 4);

const refDoc = [
  "# Typed Refs",
  "",
  "See [[law:art-1]] and [[req:REQ-01|Acceptance]].",
  "",
  "```egov-law preview",
  "title: Ref Act",
  "articles:",
  "  - num: '1'",
  "    title: Article 1",
  "    text: Scope of filing.",
  "```",
  "",
  "```traceability",
  "requirements:",
  "  - id: REQ-01",
  "    title: Acceptance check",
  "```",
].join("\n");
const nativeRefJson = spawnSync(binary, ["--json", "-"], {
  input: refDoc,
  encoding: "utf8",
});
assert.equal(nativeRefJson.status, 0, nativeRefJson.stderr);
const wasmRefRendered = JSON.parse(await loader.renderJson(refDoc));
assert.equal(wasmRefRendered.html, JSON.parse(nativeRefJson.stdout).html);
assert.match(wasmRefRendered.html, /href="#law-art-1"/);
assert.match(wasmRefRendered.html, /href="#req-REQ-01"/);

const graphFile = resolve(tmpdir(), `sorane-split-graph-${process.pid}.md`);
writeFileSync(graphFile, extractDoc, "utf8");
try {
  const nativeGraph = spawnSync(binary, ["--spec-graph-json", graphFile], { encoding: "utf8" });
  assert.equal(nativeGraph.status, 0, nativeGraph.stderr);
  const wasmGraph = await loader.buildSpecGraphJson([{ path: graphFile, source: extractDoc }]);
  assert.equal(wasmGraph, nativeGraph.stdout.trimEnd());
  const parsedGraph = JSON.parse(wasmGraph);
  assert.equal(parsedGraph.schema_version, "sorane-mark/spec-graph/v1");
  assert.ok(parsedGraph.nodes.some((n) => n.key === "req:REQ-01"));
} finally {
  rmSync(graphFile, { force: true });
}

const cache = new Map();
let customCalls = 0;
const customSource = "```widget\nhello\n```\n\n```widget\nhello\n```\n";
const customExt = {
  cache,
  customFence(req) {
    if (req.language !== "widget") return null;
    customCalls++;
    return `<div class="widget">${req.source.trim()}</div>`;
  },
};
const keyA = await loader.fenceCacheKey("hello\n", "widget");
const keyB = await loader.fenceCacheKey("hello\n", "widget");
assert.equal(keyA, keyB);
assert.equal(keyA.length, 32);
const customRendered = JSON.parse(await loader.renderJson(customSource, undefined, customExt));
assert.match(customRendered.html, /<div class="widget">hello<\/div>/);
assert.ok(customCalls >= 1 && customCalls <= 2);
const callsBeforeCacheHit = customCalls;
const customCached = JSON.parse(await loader.renderJson(customSource, undefined, customExt));
assert.equal(customCached.html, customRendered.html);
assert.equal(customCalls, callsBeforeCacheHit);
await import(pathToFileURL(resolve(directory, "element.mjs")));
const mapsOnly = await import(pathToFileURL(resolve(directory, "maps/sorane_mark.js")));
assert.equal(mapsOnly.render_json, undefined);
assert.equal(mapsOnly.fence_html("https://example.org", "link"), undefined);
const core = await import(pathToFileURL(resolve(directory, "core/sorane_mark.js")));
const selectedBody = JSON.parse(await loader.selectBodyJson(editions, options));
assert.doesNotMatch(selectedBody.text, /PRIVATE/);
assert.match(selectedBody.text, /```mermaid/);
for (const { start, end, source_start } of selectedBody.spans) {
  assert.deepEqual(Buffer.from(selectedBody.text).subarray(start, end),
    Buffer.from(editions).subarray(source_start, source_start + (end - start)));
}
for (const [mode, module] of [["accept", "diagrams"], ["reject", "plantuml"], ["review", null]]) {
  const file = mode === "accept" ? "options.json" : mode + "-options.json";
  const config = read(file);
  const expected = nativeJson(revisions, [], fileURLToPath(new URL(file, fixtures)));
  assertDocument(await loader.renderJson(revisions, config), expected, mode);
  const requests = JSON.parse(core.fence_requests_json(revisions, config));
  assert.deepEqual(requests.map(r => r.module), module ? [module] : []);
  if (module) {
    const marker = module === "diagrams" ? "```mermaid" : "```plantuml";
    assert.equal(requests[0].offset, Buffer.byteLength(revisions.slice(0, revisions.indexOf(marker))));
  }
  assert.doesNotMatch(await loader.selectBodyJson(revisions, config), /社内限定/);
}
assert.throws(() => core.fence_requests_json(revisions + "\n{--PRIVATE", options), /unclosed CriticMarkup/);
const structuralEdit = "[updated]({~~old.md~>new.md~~})\n\n" + revisions.split("...\n")[1];
assert.deepEqual(JSON.parse(core.fence_requests_json(structuralEdit, read("review-options.json"))), []);
const comparison = JSON.parse(await loader.renderJson(structuralEdit, read("review-options.json")));
assert.equal(comparison.diagnostics[0].kind, "review_source");
assert.match(comparison.html, /^<pre class="critic-source">/);
for (const source of [editions, dialects]) {
  const handoutRequests = JSON.parse(core.fence_requests_json(source, options));
  assert.deepEqual(handoutRequests.map((r) => r.module), ["diagrams"]);
  assert.equal(handoutRequests[0].offset, Buffer.byteLength(source.slice(0, source.indexOf("```mermaid"))));
  assert.doesNotMatch(JSON.stringify(handoutRequests), /PRIVATE/);
}
assert.throws(() => core.fence_requests_json(":::internal-only\nPRIVATE", options), /unclosed/);
const docsIds = JSON.parse(await loader.renderJson(read("compatibility/docs-headings.md"), read("docs-options.json")));
assert.deepEqual(docsIds.headings.slice(0, 3).map((h) => h.id), ["同じ見出し", "同じ見出し-1", "同じ見出し-2"]);
const requested = JSON.parse(core.fence_requests_json(data, options)).map(({ module }) => module);
assert.deepEqual([...new Set(requested)], ["diagrams", "maps", "calendars", "canvases"]);
const citations = JSON.parse(core.fence_requests_json(academic, options));
assert.deepEqual(citations.map(({ offset, module, info }) => [offset, module, info]), [
  [0, "references", "bibtex preview"],
  [Buffer.byteLength(academic.slice(0, academic.indexOf("```bibtex"))), "references", "bibtex preview"],
]);
assert.equal(citations[0].source, JSON.parse(options).bibliographies["library.bib"]);
assert.ok(citations.every(({ source }) => !source.includes("PRIVATE")));
assert.deepEqual(JSON.parse(core.fence_requests_json("`[@a]`\n\n```bib\nexample\n```", options)), []);
const publicationModules = JSON.parse(core.fence_requests_json(references, options)).map(({ module }) => module);
assert.deepEqual([...new Set(publicationModules)], ["references", "rdf", "terminals"]);
assert.deepEqual(JSON.parse(core.fence_requests_json(cards, options)).map(({ module, info }) => [module, info]), [
  ["specifications", 'terms title="用語"'],
  ["specifications", "references layout=tree source=full"],
]);
const semanticModules = JSON.parse(core.fence_requests_json(semantic, options)).map(({ module }) => module);
assert.deepEqual([...new Set(semanticModules)], ["grammars", "specifications", "rdf"]);
assert.deepEqual(JSON.parse(core.fence_requests_json("# Other content\n\n" + csl, options)), []);
console.log(`Split Wasm matches native in Node for ${cases.length} documents and standalone fences.`);

if (flags.includes("--browser")) {
  const { chromium } = await import("@playwright/test");
  const executablePath = process.env.SORANE_MARKUP_CHROME;
  const browser = await chromium.launch(executablePath ? { executablePath } : {});
  const groups = ["core", "diagrams", "maps", "plantuml", "specifications", "browser-mockups", "calendars", "canvases",
    "rdf", "terminals", "references", "grammars"];
  const artifacts = new Map([["/loader.mjs", "text/javascript"]]);
  for (const group of groups) {
    artifacts.set(`/${group}/sorane_mark.js`, "text/javascript");
    artifacts.set(`/${group}/sorane_mark_bg.wasm`, "application/wasm");
  }
  const render = (page, source, options) => page.evaluate(async ({ source, options }) => {
    const loader = await import("/loader.mjs");
    return loader.renderJson(source, options);
  }, { source, options });
  const wasmPath = (group) => `/${group}/sorane_mark_bg.wasm`;

  try {
    const page = await browser.newPage();
    const requests = [];
    let failMaps = false;
    await page.route("https://split-markup.test/**", (route) => {
      const path = new URL(route.request().url()).pathname;
      if (path === "/") {
        return route.fulfill({
          contentType: "text/html",
          headers: {
            "content-security-policy": "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; img-src data:; style-src 'self'",
          },
          body: '<!doctype html><meta charset="utf-8">',
        });
      }
      if (path === "/main.css") return route.fulfill({
        contentType: "text/css",
        path: join(directory, "sorane-mark.css"),
      });
      if (path === "/theme.css") return route.fulfill({ contentType: "text/css", body: styled.stylesheet.css });
      const contentType = artifacts.get(path);
      if (!contentType) return route.abort();
      requests.push(path);
      if (failMaps && path === wasmPath("maps")) return route.fulfill({ status: 503 });
      return route.fulfill({ contentType, path: join(directory, path) });
    });
    await page.goto("https://split-markup.test/");

    const plain = "## [25]{.tcy}日\n\n```rust\nfn main() {}\n```";
    assert.equal(await render(page, plain, options), nativeJson(plain));
    assert.deepEqual(requests, ["/loader.mjs", "/core/sorane_mark.js", wasmPath("core")]);
    const handoutBody = await page.evaluate(async source => {
      const api = await import("/loader.mjs");
      return api.selectBodyJson(source);
    }, editions);
    assert.deepEqual(JSON.parse(handoutBody), selectedBody);
    assert.equal(requests.length, 3, "selection does not load diagrams");
    const hidden = "---\naudience: internal\n---\n:::internal-only\n```plantuml\nPRIVATE\n```\n:::\n";
    const visible = await render(page, hidden, JSON.stringify({ audience: "external" }));
    assert.doesNotMatch(visible, /PRIVATE/);
    assert.equal(requests.length, 3, "a private diagram must not load its module");
    const review = JSON.parse(await render(page, revisions, read("review-options.json")));
    assert.match(review.html, /<del class="critic">旧稿<\/del>/);
    assert.doesNotMatch(review.html, /社内限定/);
    assert.equal(requests.length, 3, "review text must not request either diagram renderer");
    const publicationJson = await render(page, publication, options);
    assert.equal(publicationJson, nativeJson(publication));
    assert.equal(requests.length, 3, "publication directives use only the core module");
    const publicationDom = await page.evaluate((html) => {
      const body = document.createElement("article");
      body.innerHTML = html;
      return {
        mathNamespace: body.querySelector("#eq_total math")?.namespaceURI,
        linkingToFigure: body.querySelector('a[href="#fig_total"]')?.hash,
        nestedTables: body.querySelectorAll("table table").length,
        headerSpan: body.querySelector("tbody > tr > th")?.rowSpan,
      };
    }, JSON.parse(publicationJson).html);
    assert.deepEqual(publicationDom, {
      mathNamespace: "http://www.w3.org/1998/Math/MathML",
      linkingToFigure: "#fig_total",
      nestedTables: 3,
      headerSpan: 3,
    });
    const staticJson = await render(page, staticBlocks, options);
    assert.equal(staticJson, nativeJson(staticBlocks));
    assert.equal(requests.length, 3, "patch and subtitle blocks use only the core module");
    const staticDom = await page.evaluate((html) => {
      const body = document.createElement("article");
      body.innerHTML = html;
      return {
        addedLines: [...body.querySelectorAll(".patch-added ins")].map((line) => line.textContent),
        speakers: [...body.querySelectorAll(".transcript-speaker")].map((speaker) => speaker.textContent),
        lastTime: [...body.querySelectorAll("time")].at(-1)?.dateTime,
        scripts: body.querySelectorAll("script").length,
      };
    }, JSON.parse(staticJson).html);
    assert.deepEqual(staticDom, {
      addedLines: ["+ 新手順 <reviewed>", "+ 受付番号を控える"],
      speakers: ["受付係:"],
      lastTime: "PT6.020S",
      scripts: 0,
    });
    await assert.rejects(render(page, mixed, "{"), /JSON|object|column/i);
    await assert.rejects(render(page, "---\nbad: [\n---\n" + mixed, options), /YAML|bracket|sequence/i);
    assert.equal(requests.length, 3);

    failMaps = true;
    const failed = JSON.parse(await render(page, sample + "\n```mermaid\nflowchart LR\nA --> B\n```", options));
    assert.equal(failed.diagnostics.length, 2);
    assert.ok(failed.diagnostics.every(({ kind }) => kind === "invalid_fence"));
    assert.match(failed.html, /language-geojson/);
    assert.match(failed.html, /language-topojson/);
    assert.match(failed.html, /diagram--mermaid/);
    assert.equal(requests.filter((path) => path === wasmPath("maps")).length, 1);
    assert.equal(requests.filter((path) => path === wasmPath("diagrams")).length, 1);
    assert.equal(await render(page, dialects, options), nativeJson(dialects));
    assert.equal(await render(page, mermaidLabels, options), nativeJson(mermaidLabels));
    assert.equal(requests.length, 7);

    failMaps = false;
    assert.equal(await render(page, sample, options), nativeJson(sample));
    assert.equal(requests.filter((path) => path === wasmPath("maps")).length, 2);
    assert.equal(await render(page, academic, options), nativeJson(academic));
    const rendered = await render(page, allModules, options);
    assertDocument(rendered, nativeJson(allModules), "Chromium document");
    assert.equal(await render(page, cards, options), nativeJson(cards));
    const browserThemed = await page.evaluate(async ({ source, themeYaml, themeTokens, options }) => {
      const loader = await import("/loader.mjs");
      return loader.renderThemedJson(source, themeYaml, themeTokens, options);
    }, { source: themedSource, themeYaml, themeTokens, options });
    assertDocument(browserThemed, nativeThemed, "Chromium themed document");
    await page.addStyleTag({ url: "/theme.css" });
    const colors = await page.evaluate(({ html, className }) => {
      const section = document.createElement("section");
      section.innerHTML = `${html}<a href="/outside">Outside</a>`;
      document.body.append(section);
      const themed = section.querySelector(`.${className}`);
      const result = [getComputedStyle(themed).backgroundColor, getComputedStyle(themed.querySelector("a")).color,
        getComputedStyle(section.querySelector("a[href='/outside']")).color];
      section.remove();
      return result;
    }, { html: styled.html, className: styled.stylesheet.class_name });
    assert.deepEqual(colors.slice(0, 2), ["rgb(249, 250, 251)", "rgb(19, 91, 144)"]);
    assert.notEqual(colors[2], colors[1]);
    for (const name of groups.filter((group) => group !== "maps")) {
      assert.equal(requests.filter((path) => path === wasmPath(name)).length, 1, name);
    }
    await render(page, allModules, options);
    assert.equal(requests.length, artifacts.size + 1, "the loader reuses all initialized modules");
    const browserPhaseBThemed = await page.evaluate(async ({ source, themeYaml, themeTokens, options }) => {
      const loader = await import("/loader.mjs");
      return loader.renderThemedJson(source, themeYaml, themeTokens, options);
    }, { source: phaseBSource, themeYaml, themeTokens, options });
    assertDocument(browserPhaseBThemed, nativePhaseBThemed, "Chromium themed Phase B and diagrams");
    assert.equal(requests.length, artifacts.size + 1, "Phase B and themed diagrams reuse cached modules");
    const browserWave2Themed = await page.evaluate(async ({ source, themeYaml, themeTokens, options }) => {
      const loader = await import("/loader.mjs");
      return loader.renderThemedJson(source, themeYaml, themeTokens, options);
    }, { source: wave2Source, themeYaml, themeTokens, options });
    assertDocument(browserWave2Themed, nativeWave2Themed, "Chromium themed Wave 2 blocks");
    assert.equal(requests.length, artifacts.size + 1, "Wave 2 blocks reuse cached modules");
    const browserWave3Themed = await page.evaluate(async ({ source, themeYaml, themeTokens, options }) => {
      const loader = await import("/loader.mjs");
      return loader.renderThemedJson(source, themeYaml, themeTokens, options);
    }, { source: wave3Source, themeYaml, themeTokens, options });
    assertDocument(browserWave3Themed, nativeWave3Themed, "Chromium themed Wave 3 blocks");
    assert.equal(requests.length, artifacts.size + 1, "Wave 3 blocks reuse cached modules");
    const images = await page.evaluate(async (html) => {
      document.body.innerHTML = html;
      const images = [...document.images];
      await Promise.all(images.map((image) => image.decode()));
      return images.length;
    }, JSON.parse(rendered).html);
    assert.ok(images >= 16);
    await page.addStyleTag({ url: "/main.css" });
    assert.equal(await page.locator(".terminal-preview .term-fg-2").evaluate((span) => getComputedStyle(span).color),
      "rgb(126, 216, 145)");
    assert.equal(await page.locator('a[href="#sorane-bib-Guide"]').textContent(), "1, p. 12");
    assert.equal(await page.locator("#sorane-bib-Guide").count(), 1);
    assert.equal(await page.locator(".rdf-preview table").count(), 5);
    assert.equal(await page.locator(".diagram--abnf img").getAttribute("alt"), "受付メッセージの構文図");
    assert.match(await page.locator(".grammar-source code").textContent(), /2\*4DIGIT/);
    assert.equal(await page.getByText("SHACL property shapes", { exact: true }).count(), 1);

    // An actual narrow viewport must contain both the disclosure and the source view.
    const bom = JSON.parse(semantic.split("```cyclonedx preview\n")[1].split("\n```")[0]);
    const longName = `Certificate-${"x".repeat(140)}`;
    bom.components.push({ type: "cryptographic-asset", name: longName, description: "Certificate details" });
    const bomSource = JSON.stringify(bom, null, 2);
    const bomMarkdown = `\`\`\`cyclonedx preview view=crypto source=full\n${bomSource}\n\`\`\`\n`;
    const bomRendered = await render(page, bomMarkdown, options);
    assertDocument(bomRendered, nativeJson(bomMarkdown), "Chromium CycloneDX disclosure");
    await page.setViewportSize({ width: 390, height: 780 });
    await page.evaluate((html) => { document.body.innerHTML = html; }, JSON.parse(bomRendered).html);
    const component = page.locator(".cyclonedx-entry").filter({ hasText: longName });
    assert.equal(await component.locator("dl").isVisible(), false);
    await component.locator("summary").press("Enter");
    assert.equal(await component.locator("dl").isVisible(), true);
    const sourcePanel = page.locator(".cyclonedx-source");
    assert.equal(await sourcePanel.locator("pre").isVisible(), false);
    await sourcePanel.locator("summary").press("Space");
    assert.equal(await sourcePanel.locator("pre").isVisible(), true);
    assert.equal(await sourcePanel.locator("code").textContent(), `${bomSource}\n`);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 390);

    const longSummary = `OrderSummary-${"x".repeat(140)}`;
    const openapiSource = [
      "openapi: 3.1.0",
      "info: { title: Mobile Orders, version: 1.0.0 }",
      "paths:",
      "  /orders:",
      "    get:",
      "      operationId: getOrder",
      `      summary: ${longSummary}`,
      "      responses:",
      '        "200":',
      "          description: OK",
      "          content:",
      "            application/json:",
      "              schema: { type: string, format: uuid }",
    ].join("\n");
    const openapiMarkdown = `\`\`\`openapi layout=tree source=full\n${openapiSource}\n\`\`\`\n`;
    const openapiRendered = await render(page, openapiMarkdown, options);
    assertDocument(openapiRendered, nativeJson(openapiMarkdown), "Chromium OpenAPI disclosure");
    await page.evaluate((html) => { document.body.innerHTML = html; }, JSON.parse(openapiRendered).html);
    const opEntry = page.locator(".spec-entry").filter({ hasText: "GET /orders" });
    assert.equal(await opEntry.locator("dl").isVisible(), true);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 390);
    await opEntry.locator("summary").press("Enter");
    assert.equal(await opEntry.locator("dl").isVisible(), false);
    const specSource = page.locator(".spec-source");
    assert.equal(await specSource.locator("pre").isVisible(), false);
    await specSource.locator("summary").press("Space");
    assert.equal(await specSource.locator("pre").isVisible(), true);
    assert.equal(await specSource.locator("code").textContent(), `${openapiSource}\n`);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 390);
    const printSource = incidentReport.replace("stix preview", "stix preview layout=tree source=full");
    const printRendered = await render(page, printSource, options);
    assertDocument(printRendered, nativeJson(printSource), "Chromium STIX tree");
    await page.evaluate((html) => { document.body.innerHTML = html; }, JSON.parse(printRendered).html);
    const stixSection = page.locator(".sorane-stix-tree .spec-section");
    await stixSection.locator(":scope > summary").click();
    assert.equal(await stixSection.getAttribute("open"), null);
    const stixPrint = page.locator(".sorane-stix-print");
    assert.equal(await stixPrint.isVisible(), false);
    const stixSource = page.locator(".sorane-stix-tree .spec-source");
    await stixSource.locator("summary").click();
    await page.emulateMedia({ media: "print" });
    assert.equal(await stixPrint.getByText("login-check.example", { exact: true }).isVisible(), true);
    assert.equal(await stixSource.isVisible(), false);
    await page.emulateMedia({ media: "screen" });
    console.log("Chromium loads only used modules, shares concurrent loads, preserves failed fences, and retries a failed module.");
  } finally {
    await browser.close();
  }
}
