---
title: Syntax Quick Reference
description: One-page cheatsheet of inline markup, publication editions, layout blocks, and all bare vs opt-in preview code fences.
lang: en
section: Reference
---

# Syntax Quick Reference

Back to [README](../README.md) · [Canonical soraneMark v2 Reference](canonical-v2-reference.md) · [soraneMark 記法完全ガイド (日本語)](sorane-mark-guide.md).

This cheatsheet summarizes all Markdown extensions, inline/block annotations,
and fenced renderers supported by `sorane-mark`. See [Editions, Publication Markup, and References](editions-and-publication.md)
and [Diagrams, Charts, and Specification Fences](diagrams-and-fences.md) for full details and edge cases,
and [examples/README.md](../examples/README.md) for runnable sample documents.

## Front matter metadata

- YAML: wrap a single mapping with `---` … `---` (or `---` … `...`). Strict indentation, YAML 1.2 Core booleans (`off`/`yes` stay strings), no aliases/merges/duplicate keys/custom tags.
- TOML: wrap a single table with `+++` … `+++`. Finite floats required; dates/times become strings.

| Key | Purpose | Example |
| --- | --- | --- |
| `title` | Standalone HTML title, title page heading, and `llms.txt` entry title | `title: Developer Guide` |
| `subtitle` | Optional subtitle on standalone HTML title page and Typst title block | `subtitle: Edition 2026` |
| `author` | Author metadata (`<meta name="author">`, title page, Typst document) | `author: soraneMark Team` |
| `date` | Issued date (`dcterms.issued`, title page, Typst title block; `issued` alias) | `date: "2026-12-18"` |
| `description` | Summary text for `AiMarkdownDocument` and `llms.txt` | `description: Public API reference` |
| `audience` | Visibility edition (`external` default, or `internal`) | `audience: internal` |
| `manual_profile` | Manual target (`student` default, or `instructor`) | `manual_profile: instructor` |
| `vars` | Reusable single-line values expanded as `{{vars.k}}` or `{{k}}` | `vars: { release: "0.5.0" }` |
| `lang` | Explicit cross-reference language (`ja` / `en`) and standalone `<html lang>` | `lang: ja` |
| `citation_style` | Inline citation format (`ieee` default, `apa`, `sist02`, or a host `csl_styles` key) | `citation_style: apa` |
| `csl` | Host-supplied custom CSL XML stylesheet key (`RenderOptions.csl_styles`) | `csl: custom.csl` |
| `bibliography_sort` | Bibliography ordering (`citation-order` default, or `author`) | `bibliography_sort: author` |
| `bibliography` | External host bibliography key (`.bib`, `.bibtex`, `.json`) | `bibliography: refs.bib` |
| `math_macros` | Document-wide LaTeX math macro definitions (max 128) | `math_macros: { R: "\\mathbb{R}" }` |
| `crossref_numbering` | Cross-reference numbering scope (`document` default, or `chapter` reset per `# H1`) | `crossref_numbering: chapter` |
| `hard_line_breaks` | Convert soft line breaks inside paragraphs into `<br />` | `hard_line_breaks: true` |
| `prepress` / `bleed` / `marks` | `@page` bleed/marks and `sorane-typeset` prepress metadata (`bleed: 3mm`, `marks: crop cross`) | `bleed: 3mm` |
| `section` | Explicit `llms.txt` section heading override | `section: Reference` |
| `llms_optional` | Place entry under `## Optional` in `llms.txt` (`optional` alias) | `llms_optional: true` |
| `status` | MADR decision status (`proposed`, `accepted`, etc.) | `status: accepted` |
| `x-ibis-blocks` | Tone/title overrides for canonical callouts without an explicit title | `x-ibis-blocks: ...` |
| `dialect` | Optional transitional input dialect pre-translator (`canonical` default, `auto`, `legacy-v1`, `vfm`, `zenn`, `myst`, `obsidian`, `aozora`, `gfm-alerts`) | `dialect: auto` |

## Inline markup (Canonical v2)

| Feature | Syntax | Notes |
| --- | --- | --- |
| Ruby | `{漢字\|かんじ}`, `{親\|上\|下}` | Supports double-sided `<rtc>` ruby; escapes `\|` inside pipe tables (Aozora `《》` moved to `--dialect aozora`) |
| Emphasis dots | `[傍点]{.em}` | Emits `.sorane-emphasis` (`text-emphasis: filled dot`) (Aozora `《《》》` moved to `--dialect aozora`) |
| Warichu | `（[電磁的記録を含む]{.warichu}）` | Emits `.sorane-warichu`. Vertical sorane-typeset output uses two half-size columns. Other renderers retain the text. |
| Tate-chu-yoko | `[25]{.tcy}` | Emits `.sorane-tcy` (`text-combine-upright: all`) |
| Kanbun & typography | `[レ]{.kaeriten}`, `[ク]{.okurigana}`, `[―]{.tateten}`, `[保持]{.nobr}`, `[123]{.horizontal}`, `[SC]{.smallcaps}`, `[頭]{.dropcap}` | Emits `.sorane-*` spans aligned with `sorane-typeset` |
| Generic span attrs | `[text]{#id .cls1 .cls2}` | Strict `#id` / `.class` allowlist (rejects `on*`, `style`, quotes) |
| Highlight / Underline | `==highlight==`, `++underline++` | Core inline spans |
| Super / Subscript | `^sup^`, `~sub~` | Core inline spans (`~~strike~~` remains strikethrough) |
| Keyboard keys | `<kbd>Ctrl</kbd>+<kbd>S</kbd>` | Renders escaped `[Ctrl]+[S]` labels safely |
| Inline / Display math | `$E=mc^2$`, `$$...$$`, ```` ```math ```` / `latex` / `tex` | Renders to MathML with global `math_macros` and equation counter |
| Glossary term | `[[term:id]]`, `[[term:id\|label]]` | Requires host `RenderOptions.glossary` |
| Cross-reference target | `![alt](src){#fig:arch}`, `$$...$$ {#eq:mass}`, `Table: Summary {#tbl:rates}`, `## Title {#sec:id}` | Prefix kinds: `fig:`, `tbl:`, `eq:`, `sec:`, `lst:`, `algo:`, `def:`, `ex:`, `thm:`, `lem:`, `prop:`, `cor:` (no space before `{#fig:id}`; flush-right equation numbers when `sectionize: true` or via `:::math` `:label: eq:...`) |
| Cross-reference link | `@fig:arch`, `@tbl:rates`, `@eq:mass`, `@sec:id`, `@lst:code`, `@algo:id`, `@def:term`, `@ex:id`, `@thm:id`, `@lem:id`, `@prop:id`, `@cor:id`, `@policy:P-1` | Forward references and chapter-scoped numbering (`crossref_numbering: chapter`) supported |
| Typed entity reference | `[[req:REQ-1]]`, `[[law:art-1]]`, `[[ctrl:C-1]]`, `[[op:...]]`, `[[wf:...]]`, `[[rule:...]]`, `[[decision:...]]`, `[[screen:...]]`, `[[dataset:...]]`, `[[threat:...]]`, `[[err:...]]`, `[[algo:...]]`, `[[issue:...]]`, `[[ref:...]]` | Deterministic anchor links across `:::requirement`, `:::issue`, `:::algorithm`, and spec fences |
| Inline footnote | `text^[Inline *note* with link]` | Desugars to standard footnote supporting `Endnotes` and `InlinePaged`; escape with `\^[` |
| Index term & sidenote | `[term]{.index sub="..." sort="..."}`, `[note]{.sidenote}`, `[^sn-1]`, `[^norm-1]`, `[^ed-1]` | Inline index markers for `:::index`, print margin sidenotes (`float: sidenote`), and named footnote streams (`data-footnote-stream`) |
| Citations | `[@knuth1984, p. 99; @guide]`, `[see -@knuth1984]`, `@knuth1984`, `{{cite:Tanaka:1041#12–15}}` | Supports prefixes, suppress-author, narrative `@key`, 3+ range compression, year disambiguation, and rich CSL output |
| Inline redaction | `[redacted: internal note]` | Shows `[REDACTED]` in `external` edition |
| Inline include | `{{include:snippets/note.md}}` | Expands Markdown snippet (stripping front matter) before parsing |
| CriticMarkup | `{++ins++}`, `{--del--}`, `{~~old~>new~~}`, `{>>comment<<}`, `{==mark==}` | Optional `author: text`; controlled by host `RenderOptions::critic_markup` |

## Block & edition containers

| Block syntax | Output / Effect |
| --- | --- |
| `:::internal-only` … `:::` | Included only when `audience` is `internal` |
| `:::redacted` … `:::` | Replaced with `[REDACTED]` when `audience` is `external` |
| `:::answer` … `:::` | Replaced with `[ 解答欄 ]` when `manual_profile` is `student` |
| `:::instructor-only` … `:::` | Included only when `manual_profile` is `instructor` |
| `:::only doc,slides` / `:::exclude rag` / `:::slide-only` / `:::summary-only` / `:::rag-only` … `:::` | Conditional target filtering controlled by `RenderOptions.targets` or front matter `targets:` |
| `:::include snippets/common.md` | Expands Markdown snippet (stripping front matter) before parsing |
| `:::handout` / `:::doc-only` / `:::notes` / `:::speaker-notes` | Handout renderer keeps `handout`/`doc-only`, omits `notes`/`speaker-notes` unless `preserve_speaker_notes` is set |
| `:::requirement{id=REQ-01 level=MUST basis=law:art-1 since=1.0 component=core profile=web}` … `:::` | Normative requirement card with lifecycle/profile metadata, deterministic anchor, graph edges, and `normative-ambiguity` linting |
| `:::informative` / `:::non-normative` / `:::normative` / `:::example` / `:::issue` / `:::algorithm` / `:::sidenote` … `:::` | Technical specification blocks (`informative-normative-keyword` and `open-spec-issue` linted in `standards` profile) |
| `:::theorem{id=... title="..."}` / `:::lemma` / `:::proposition` / `:::corollary` / `:::proof [Title]` / `:::epigraph [Author]` … `:::` | Academic environments with forward `@thm:`/`@lem:`/`@prop:`/`@cor:` refs, `.sorane-qed` mark, and `<figure class="sorane-epigraph">` |
| `:::frontmatter` / `:::mainmatter` / `:::appendix` / `:::backmatter` … `:::` | Single-document book divisions emitting `section[data-matter="..."]` and first-occurrence `data-matter-start="..."` |
| `::: {#id .cls1 .cls2}` … `:::` | Generic container `<div>` with strict `#id` / `.class` attribute allowlist |
| `Table: Caption {#tbl:id}` / `表: キャプション` | Paragraph immediately before or after a GFM table emits semantic `<table><caption>...</caption>` with inline formatting |
| `:::index [Title]`, `:::list-of-figures`, `:::list-of-tables`, `:::list-of-requirements`, `:::list-of-issues` | Auto-generated back-of-book index and figure/table/requirement/issue catalogs |
| `:::note`, `:::tip`, `:::important`, `:::warning`, `:::caution`, `:::details` | Canonical callouts (`+` open / `-` closed fold on name, e.g. `:::note+[Title]`, `:::warning- Title`; inline Markdown parsed in explicit titles; `:::caution` keeps distinct `caution` tone; nestable with `::::`) |
| `Term` + `:   Definition` | Definition list (`<dl><dt><dd>`, supporting multiple terms/definitions and indented blocks) |
| `:::tabs` + `:::tab[Label]` (`active`/`default`) … `:::` | CSS-only tabbed panels (zero JS; expands all panels with titles on print) |
| `:::steps [Title]` … `:::` | Numbered step-by-step guide styling top-level ordered lists or headings |
| `:::columns [2\|3\|4] [ratio=] [align=]` + `:::column` or `:::columnbreak` | Responsive CSS Grid multi-column layout (`ratio`: `2:1`, `1:2`, `3:2`, `2:3`, `3:1`, `1:3`, `1:2:1`) |
| `:::cards [2\|3\|4]` + `:::card[Title]` … `:::` | Responsive card grid with optional card headings |
| `:::lead`, `:::center`, `:::align left\|center\|right` … `:::` | Lead intro typography and CSP-safe block alignment containers |
| `:::pagebreak [right\|recto\|left\|verso]` | Single-line CSS Paged Media page break (`#pagebreak()` in Typst; omitted in AI Markdown) |
| `:::page landscape\|portrait\|wide\|cover\|colophon` … `:::` | Named page container (`role="doc-cover"` / `role="doc-colophon"` for cover/colophon; wrapper omitted in AI Markdown) |
| `:::section break=...\|size=...\|orientation=...\|margin=...\|columns=...` … `:::section end` | Dynamic `@page` section switch (`next-page`, `odd-page`, `even-page`, `continuous`, `next-column`) |
| `:::finding-summary` / `:::ioc` / `:::timeline` … `:::` | Security report summary box, Indicators of Compromise table, and chronological timeline list |
| `{#id align=left\|center\|right\|justify\|both\|distribute}` | Paragraph attributes emitting `<p id="..." class="sorane-align-...">` (`text-align=` alias accepted) |
| ```` ```rust{2,4} title="src/main.rs" hl="6-8" linenos start=10 ```` | Code block header title/filename, highlighted line ranges, and copy-safe line-number gutter |
| `:::figure url`, `:::math` | Canonical figure & math directives (`:float: top\|bottom\|block-start\|block-end\|snap-block` on figures, `:label: eq:*` flush-right numbering on math) |
| `:::toc` / `::: toc [depth=1..=6]` | Table of contents linked to heading IDs |
| `:::bibliography` / `::: bibliography [locale]` | Manual bibliography placement (default: end of document) |
| Table spans | Trailing `<!-- colspan:2 -->`, `<!-- vmerge:start -->`, `<!-- vmerge:continue -->`, `<!-- nested-table -->` |

## Transitional Dialect Translator (`v2.0.0`)

External and v1 legacy dialects are handled outside the core parser by `sorane_mark::dialect` (opt-in via `RenderOptions.dialect`, front matter `dialect:`, or CLI `--dialect`):

| Dialect | Translates to Canonical v2 |
| --- | --- |
| `canonical` (default) | None (strict Canonical soraneMark v2 only) |
| `auto` / `legacy-v1` | All rules below (`vfm`, `zenn`, `myst`, `obsidian`, `aozora`, `gfm-alerts`) |
| `aozora` | `漢字《かんじ》` / `｜親《よみ》` → `{親\|よみ}`, `《《語》》` → `[語]{.em}` |
| `zenn` | `:::message` / `:::info` → `:::note`, `:::danger` / `:::message alert` → `:::caution`, `:::hint` → `:::tip`, `:::attention` → `:::warning` |
| `myst` | ```` ```{figure} ```` / ```` ```{math} ```` / `:::{note}` → colon form, `(label)=` → `{#label}`, `` {ref}`Label <id>` `` → `[Label](#id)` |
| `gfm-alerts` | `> [!NOTE]` / `> [!WARNING]+ Title` → `:::note` / `:::warning+[Title]` |
| `obsidian` | `[[Note#Heading\|Label]]` / `![[img.png]]` → standard Markdown links/images (preserving `[[term:...]]` / `[[req:...]]`) and GFM alerts |
| `vfm` | `[TOC]` → `:::toc`, `[[bibliography]]` / `{{bibliography}}` → `:::bibliography`, `![alt](src) {#fig:id}` → `![alt](src){#fig:id}`, plus Aozora ruby/bouten |

Migrate files in place or check in CI with:

```bash
sorane-render migrate --from auto --check docs/
sorane-render migrate --from auto --in-place docs/
```

## Fenced blocks quick index

Most specification, config, legal, infrastructure, and structured-data renderers require an explicit `preview` (or `diagram`) token on the fence info line so plain language fences (such as ```` ```regex ```` or ```` ```k8s ````) stay ordinary syntax-highlighted code blocks.

### Shared attributes

- `layout=table | tree | source | json | diagram | svg | provision | parallel` (supported values vary by fence)
- `source=full` (append collapsible original source disclosure) or `source=none` (grammars)
- `title="..."` (custom table/figure title), `alt="..."` (accessible SVG/PNG text), `caption="..."` (visual figure caption)
- `mask=false` (reveal automatically masked secrets/sensitive values where supported)

### By domain

| Category | Bare fence (renders directly) | Opt-in fence (`preview` / `diagram` required) |
| --- | --- | --- |
| **Diagrams & Charts** | `mermaid`, `plantuml` / `puml`, `dot` / `graphviz`, `d2`, `c4`, `bpmn`, `bpmn-yaml`, `structurizr`, `chart`, `wavedrom`, `dbml`, `protobuf` / `proto`, `graphql`, `cargo-metadata`, `go-mod-graph`, `package-lock`, `markdown-outline`, `json-mindmap`, `ascii-art`, `aasvg`, `ditaa`, `rfc-diagram`, `svgbob`, `tree` / `filetree`, `trace-waterfall`, `packet`, `bitfield`, `incident` / `postmortem` | `otel-trace preview`, `stix preview`; `sql-ddl diagram`, `openapi diagram`, `json-schema diagram`, `json diagram`, `markdown diagram` / `md diagram` |
| **Maps, Time & Graph** | `geojson`, `topojson`, `jsoncanvas` | `gpx preview`, `icalendar preview`, `turtle preview` / `ttl preview`, `ntriples preview` (`view=skos \| shacl`), `csvw preview`, `json-ld preview` / `jsonld preview` |
| **Terminals & Text** | `prompt` | `ansi preview`, `asciicast preview`, `diff preview` / `patch preview`, `vtt preview` / `webvtt preview`, `srt preview`, `bibtex preview`, `csl-json preview`, `typst preview` |
| **Legal, Bilingual & Grammars** | `amendment`, `law-diff`, `bilingual`, `parallel-text`, `form-spec`, `application-form`, `dcat`, `dcat-ap`, `dpia`, `pia`, `ocds`, `open-contracting`, `vpat`, `acr` | `egov-law preview`, `law-provision preview`, `akoma-ntoso preview` / `akn preview`, `abnf preview`, `ebnf preview`, `cddl preview`, `regex preview` |
| **Infrastructure & Security** | `algorithm`, `error-codes` / `diagnostics`, `limits` / `security-budgets`, `compat-matrix` / `feature-matrix`, `glyph-table` / `ivs-map` | `tfplan preview` / `terraform-plan preview`, `k8s preview` / `kubernetes preview` (`layout=diagram`), `csp preview`, `dns preview` / `zonefile preview`, `wireguard preview` / `wg preview` (`layout=diagram`), `ssh-config preview`, `oscal preview`, `csaf preview` / `csaf-vex preview`, `osv preview`, `sigma preview`, `slsa preview` / `in-toto preview` / `intoto preview`, `x509 preview` / `pem preview` / `csr preview`, `sd-jwt preview`, `cose preview` / `cwt preview`, `did preview` / `did-doc preview`, `vc preview` / `verifiable-credential preview`, `rego preview` / `opa preview`, `cedar preview`, `aws-iam preview` / `iam-policy preview` |
| **Server, Containers & Web Crawl** | — | `dockerfile preview` / `containerfile preview`, `systemd preview` / `systemd-unit preview`, `nginx preview`, `robots preview` / `robots-txt preview`, `security-txt preview` / `security.txt preview`, `sitemap preview` |
| **APIs, SBOM, Config, Telemetry & AI** | `openapi`, `json-schema`, `gherkin`, `decision-table`, `dmn`, `traceability`, `sql-ddl`, `ui-spec`, `raci`, `slo`, `adr`, `network-matrix`, `iam-matrix`, `terms`, `conformance` | `asyncapi preview`, `arazzo preview`, `openapi-overlay preview`, `openrpc preview`, `table-schema preview`, `cyclonedx preview`, `sarif preview`, `spdx preview`, `vex preview`, `har preview`, `http-exchange preview`, `jwt preview`, `jwks preview`, `cron preview` / `crontab preview`, `dotenv preview` / `env preview`, `ini preview`, `properties preview`, `prometheus preview` / `openmetrics preview`, `prom-rules preview` / `prometheus-rules preview`, `otel-collector preview` (`layout=diagram`), `json-patch preview`, `json-merge-patch preview`, `github-actions preview` (`layout=diagram`), `gitlab-ci preview` (`layout=diagram`), `docker-compose preview` (`layout=diagram`), `graphql preview`, `rss preview`, `atom preview`, `openslo preview`, `cloudevents preview` / `cloudevent preview`, `a2a-card preview` / `agent-card preview`, `mcp-tools preview` / `mcp preview`, `aibom preview` / `ml-bom preview` |
| **Single-Source Catalogs & Visual Sheets** | `policy`, `policy-list`, `policy-refs`, `sheet`, `overview-sheet`, `policy-sheet`, `era-timeline`, `policy-timeline`, `annotated-image`, `callout-image` | — |
| **Structured Data & Core Media** | `browser`, `window` (`browser html`), `svg`, `qr` / `qrcode`, `link` / `url`, `csv`, `tsv` | `json preview`, `jsonl preview` / `ndjson preview`, `yaml preview` / `yml preview`, `toml preview`, `csv preview`, `tsv preview` / `tab preview`, `xml preview` |
