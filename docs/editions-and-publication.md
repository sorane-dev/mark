---
title: Editions, Publication Markup, and References
description: YAML/TOML metadata, audience/manual_profile editions, targets, includes, CriticMarkup, variables, heading IDs, cross-references, and citations.
lang: en
section: Reference
---

# Editions, Publication Markup, and References

Back to [README](../README.md) · [soraneMark 記法完全ガイド (日本語)](sorane-mark-guide.md).

## Front matter metadata

`parse_metadata` reads a standalone YAML or TOML mapping using the same rules as
front matter. For a Markdown document, start with `---` for YAML or `+++` for
TOML and close the block with the same delimiter on its own line. YAML also accepts
`...` as its closing delimiter. A line within
a TOML multiline string belongs to that value. A block with a delimiter-looking
line inside a value requires an actual closing delimiter outside the string.
Malformed delimited metadata is an error. An opening with no delimiter-looking
closing line remains part of the Markdown. UTF-8 BOM and CRLF are supported.

YAML uses strict indentation and YAML 1.2 Core boolean spellings. Values such
as `off` and `yes` stay strings, as in existing Sites settings. Metadata uses a
single mapping. YAML aliases, duplicate keys, merges, and custom tags are
rejected. TOML dates and times become strings in the structured result, and
non-finite floats are rejected. Optional presentation/index fields such as
`title`, `description`, `section`, `llms_optional` (or `optional`), and `lang`
drive standalone HTML headers and AI-ready `llms.txt` exports.


## Document editions

For a public handout, pin the audience and training profile in the host. Pass
this JSON to `sorane-render --options public.json page.md`,
`sorane-preview --options public.json --watch page.md` or the Wasm renderer.

```json
{ "audience": "external", "manual_profile": "student" }
```

An explicit host setting overrides the corresponding front matter key. Otherwise
Mark reads the key from YAML or TOML. When both are absent Mark defaults to
`external` and `student`. Set `audience: internal` and `manual_profile: instructor`
to see both sets of restricted material. Public builds that accept author-supplied
front matter should always pass the public settings explicitly.

| Markdown | External or student edition | Internal or instructor edition |
| --- | --- | --- |
| `:::internal-only` | Omit | Include the body |
| `:::redacted` or `[redacted: text]` | Show `[REDACTED]` | Include the body or text |
| `:::answer` | Show `[ 解答欄 ]` | Include the answer |
| `:::instructor-only` | Omit | Include the body |

The first two rows use `audience`, the last two use `manual_profile`. Put the
container opener and closing `:::` on their own lines. Inline redactions must
close on the same line. Normal code examples remain literal. Wrap an entire
code fence in a restricted container to hide its source. An unclosed control
or an unknown profile needed by a control fails rendering with a byte offset.

Mark renders the handout. It includes `:::handout` and `:::doc-only` bodies,
omits `:::notes` and `:::speaker-notes`, and drops presenter comments starting
a line in Marp decks. See the [handout example](../tests/fixtures/compatibility/editions.md).

Selection happens before building the table of contents, collecting headings
and fences, or requesting split Wasm modules. Front matter remains in the JSON
result. Keep private data out of metadata and publish only the selected output.
Hosts that separately index the original source or submit standalone fences
must apply the same selection themselves.

### Check shared incident-report artifacts

Set the [TLP 2.0 label](https://www.first.org/tlp/) for the intended sharing
audience with front matter `tlp`. The standalone print stylesheet places
recognized labels in every page header and footer. Set `tlp_restrictions` to
add a short, single-line restriction to both, including the cover. Pin the publication audience
separately through host options. Put whole private fences and private image
references in `:::internal-only` so that they are removed before rendering
tables, SVG, links, and source disclosures.

Save the sharing policy in a local JSON file. A relative `deny_file` is resolved
from the policy file directory. Omit `allow_https_hosts` to reject external
PDF links. Set `expected_tlp` and optionally `expected_tlp_restrictions` when the
report must display those markings.

```json
{
  "deny_file": "private-values.txt",
  "expected_tlp": "TLP:CLEAR"
}
```

Publish with the checked workflow after installing `sorane-render`,
`sorane-typeset`, Poppler, and Python's `pypdf`.

```sh
python3 scripts/publish-document.py export report.md --policy public-policy.json --output report-public
python3 scripts/publish-document.py review report.md > edition-review.json
```

The export pins the external audience and student profile. It creates a
new directory with `document.html`, `document.pdf` and `layout.json` when
lint, native layout and artifact checks pass. The layout report contains
physical and display page numbers, named page sizes, content item counts,
outlines, anchor locations, unresolved fragments and convergence status.
Pages with zero tagged content items are candidates for visual review.
Run `sorane-typeset --layout-report layout.json` to generate the same
report for other documents. Use `--strict-layout` to stop PDF delivery
on nonconvergence or unresolved internal links.

The separate edition review lists the original line and column of
removed headings, tables, images, diagrams, fences and links. It also
lists reference diagnostics introduced by the public edition. The report
contains types and positions only. Keep it with the internal source.
Pass `--include-dir` explicitly when either command needs includes.

Create a private UTF-8 deny file with one known private literal per line, such
as an internal case identifier or hostname. Use the external options above
when rendering and check the files actually being shared. The PDF checks use
Poppler (`pdftotext` and `pdfinfo`) and Python's `pypdf`
(`python3 -m pip install pypdf`).

```sh
sorane-render --options public.json --standalone --target-counter-pages report.md > report-public.html
sorane-render --options public.json --resolved-markdown --keep-front-matter report.md > report-public.md
sorane-typeset --auto-fonts --pdf-standard pdf-ua1 -o report-public.pdf report-public.html
python3 scripts/check-publication.py --deny-file private-values.txt --strict-pdf \
  --expected-tlp TLP:CLEAR --require-tagged report-public.html report-public.md report-public.pdf
```

The checker scans Markdown, HTML, SVG and embedded SVG data URLs, including
Mark's base64 figures. The PDF inspection scans text, metadata and object
strings such as bookmark titles, annotation contents, form fields and link
destinations. `--strict-pdf` rejects attachments, interactive forms, layers,
active content, non-link annotations, and external links. To permit a
specific HTTPS host, repeat `--allow-https-host HOST` for each exact host.
`--expected-tlp` checks the top and bottom of every PDF page. Also pass
`--expected-tlp-restrictions "…"` when a restriction must appear next to the
label in both positions.
`--require-tagged` inspects the structure tree, the ancestry of table cells
and the presence of figure descriptions. `--check-tag-order` also checks
document language, heading levels in the tag tree and table header scope.
The publication policy enables those checks. The end-to-end suite also
verifies logical tag order and spans in representative merged tables. Use those checks alongside the
renderer and an accessibility review. Review rasterized text and source
images visually before publishing.

Run the linter with the external options to catch fragment links to sections
that were removed from that edition.

The checker exits with 1 for findings and 2 when an inspection fails. It
reports the deny-file line number and avoids printing matching text. Keep the
private deny file out of the publication output.

For the [sample report](../examples/security-incident.md), run
`node scripts/check-incident-publication.mjs SORANE_RENDER SORANE_TYPESET OUTPUT_DIRECTORY`
after building both binaries and installing the Playwright Chromium browser.
Set `SORANE_REPORT_BROWSER_CHANNEL=chrome` to use installed Chrome. The
check compares the same selected HTML in Chromium and `sorane-typeset`,
checks the printed technical appendix and tagged structure, and verifies the
native page references against the actual target pages. In Chromium, readers
can follow the internal links and the printed evidence IDs. Set
`--target-counter-pages` for page numbers in `sorane-typeset`.

### Targets, includes, catalogs, and project profiles

- **Target filtering (`:::only`, `:::exclude`)**: filter blocks across outputs (such as `doc`, `slides`, `summary`, `full`, or `rag`) via `RenderOptions.targets`, CLI `--target`, `<sorane-mark targets="...">`, or front matter `targets:`. Shorthand aliases `:::slide-only`, `:::summary-only`, and `:::rag-only` are also supported, and `preserve_speaker_notes` retains `:::notes` / `:::speaker-notes`.
- **Includes (`:::include PATH`, `{{include:PATH}}`)**: embed reusable Markdown snippets loaded via `RenderOptions.includes`, CLI `--include-dir`, or `include_dir` in `sorane-mark.toml` (front matter in included files is stripped and nesting/cycles are bounded). Workspace linting (`lint_workspace`) validates cross-file include resolution and emits `circular-include` on dependency cycles.
- **Policy catalogs and executive sheets**: define items in `policy` / `policy-list` fences, cite them with `@policy:ID` or `policy-refs` fences across one document or an entire workspace (`duplicate-policy-id`, `unresolved-policy-ref`), and lay out 2D grids with `sheet` / `overview-sheet` / `policy-sheet`, plus visual `era-timeline` and `annotated-image` fences.
- **Named `[profiles.<name>]` in `sorane-mark.toml`**: declare per-edition overrides for `options`, `lint`, `theme`, `standalone`, `cache_dir`, `include_dir`, `vars_files`, `[chunks]`, and `[llms]`, and activate via `ProjectConfig::resolve_profile` or `--profile NAME`.
- **Authoring container preservation (`EditionContainerMode::PreserveAuthoring`)**: set `RenderOptions::edition_containers` (or `edition_containers: "preserve-authoring"` in JSON/`sorane-mark.toml`) to retain visible edition container fences (`:::internal-only`, `:::redacted`, `:::answer`, `:::instructor-only`) for downstream authoring pipelines such as `soraneDocs`, while still omitting or redacting hidden containers.
- **Host-agnostic asset loading (`AssetResolver`, `FsAssetResolver`, `discover_project_config`)**: resolve front matter `vars_file` / `vars_files` and recursive `:::include` / `{{include:...}}` snippets purely via `resolve_document_assets(source, &resolver)` (with `is_safe_relative_asset_path` normalization and traversal checks) or the confined native `FsAssetResolver` (symlink-escape guard and 2 MiB file cap). Use `discover_project_config(start_dir)` to find the nearest `sorane-mark.toml` stopping at `.git`, home, temp, or Unix UID boundaries.

### Tracked changes and comments

The default publication accepts CriticMarkup edits. Set `critic_markup` in
the host's JSON options or `RenderOptions::critic_markup` in Rust. This is a
host-only choice. Front matter such as `track_changes: true` cannot enable
review output.

| Source | `accept` (default) | `reject` | `review` |
| --- | --- | --- | --- |
| `{++担当: 追記++}` | 追記 | Omit | Insertion with author |
| `{--旧文--}` | Omit | 旧文 | Deletion |
| `{~~旧~>新~~}` | 新 | 旧 | Deletion followed by insertion |
| `{>>担当: 要確認<<}` | Omit | Omit | Comment with author |
| `{==注目==}` | 注目 | 注目 | Highlight |

For insertions, deletions and comments, separate an optional author from the
text with a colon and a space. Times like `10:30` and URLs keep their colons.
Use a code span or a fenced code block for literal examples. Code and math
are left alone. Changes may span lines and nest up to 32 levels. An unclosed
change or a substitution without exactly one `~>` stops rendering and
selection with the original UTF-8 byte position.

```sh
sorane-render tests/fixtures/compatibility/revisions.md
sorane-render --options tests/fixtures/reject-options.json tests/fixtures/compatibility/revisions.md
sorane-preview --options tests/fixtures/review-options.json --watch tests/fixtures/compatibility/revisions.md
```

Use `accept` or `reject` for publishing and indexing. Mark applies audience
restrictions before selecting revisions and checks the resulting Markdown
again for newly exposed restrictions. Only the selected text contributes to
headings, citations, diagrams and search results. Hosts such as `soraneDocs`
can also call `extract_critic_markup(source, &options)` (Wasm
`extract_critic_markup_json`) to retrieve structured `CriticChange` records
(kind, optional author, `TextSpan`, `old_text`, `new_text`, and nested
`children`) from the selected edition without exposing changes inside hidden
blocks.

**Review output includes earlier text, authors and comments.** In this mode
`select_body` returns the visible manuscript with its CriticMarkup intact.
The HTML preview shows changed content as escaped text, including any Markdown
syntax inside it. If a change occurs in a structural position such as a link
destination, the preview shows the annotated Markdown source for the whole
document, reports `review_source` and skips all fence renderers.


## Front matter variables

Put reusable values in the `vars` mapping in YAML or TOML front matter.
For example, `vars: { release: { version: "2.1" } }` supplies
`{{vars.release.version}}` and `{{release.version}}` in the Markdown body.
Mark substitutes single-line strings, numbers and booleans, including in
fence bodies. Unknown keys and escaped placeholders stay literal. Values
are inserted once as Markdown or fence source. Mark checks public-content
restrictions again after expansion. Substituted bytes have no source span.
An expansion that inserts more than 1 MiB produces an error.

When calling `resolve_markdown` with `include_front_matter: true`, set
`ResolveOptions::expand_front_matter_vars = true` to also expand
`{{vars.*}}` placeholders in front matter fields (such as `title`) while
leaving the top-level YAML `vars:` or TOML `[vars]` definition block intact.

## Heading IDs

The default `heading_ids: "sites"` preserves published Sites URLs. For a Docs
manuscript, use [docs-options.json](../tests/fixtures/docs-options.json) with
`--options`, or set `RenderOptions::heading_ids` to `HeadingIds::Docs` in Rust.
The Docs profile keeps Unicode letters, numbers, combining marks and underscores.
Each ASCII space becomes a hyphen. Explicit targets take precedence in both
profiles. Mark uses `section` for an otherwise empty ID and reserves footnote IDs.

| Heading sequence | Sites | Docs |
| --- | --- | --- |
| Three headings named 受付 | `受付`, `受付-2`, `受付-3` | `受付`, `受付-1`, `受付-2` |
| A - B | `a-b` | `a---b` |
| Über Cafe | `ber-cafe` | `über-cafe` |

Choose the same profile for preview, publishing, and indexing. Check existing
fragment links before switching a published site. A link to `#受付-2` goes to
different headings in the two profiles. Use explicit IDs for permanent links.

## Figure numbers and citations

In the [academic example](../tests/fixtures/compatibility/academic.md),
`@fig:flow` links to `システム構成図 {#fig:flow}`. Labels at the end of a
paragraph or on a heading may use `fig:`, `tbl:`, `eq:` or `sec:` followed by
ASCII letters, digits, underscores or hyphens. Each kind has its own counter.
Section headings keep their titles. Use `lang: ja` for Japanese labels and
`lang: en` for English. Without a language, Mark checks the selected source
for kana or kanji. References can precede their targets. Missing or ambiguous
targets retain the reference text and produce `unresolved_reference` or
`duplicate_label` diagnostics with original UTF-8 offsets.

With the `references` feature, a citation such as `[@knuth1984, p. 99; @guide]`
activates plain `bib`, `bibtex` and `csl-json` fences anywhere in the selected
document. Keys may contain ASCII letters, digits, `_`, `-` and `.`. The list
includes cited entries in first-use order. Insert `::: bibliography` in its
own paragraph to place it manually. Otherwise Mark adds a References heading
and list at the end. Code, link labels, image descriptions, math and escaped
examples do not activate citation processing.

| Front matter | Inline example |
| --- | --- |
| `citation_style: ieee` (default) | `[1, p. 99]` |
| `citation_style: apa` | `(Knuth, 1984, p. 99)` |
| `citation_style: sist02` | `1), p. 99` |

These are Docs-compatible inline conventions. Sorane's bundled CSL styles
format the entries. To supply an external source, set `bibliography: library.bib`
and pass its contents in `RenderOptions.bibliographies` or the CLI options JSON.

```json
{
  "bibliographies": {
    "library.bib": "@book{guide, title={Reading guide}, author={Smith, Kim}, year={2004}}"
  }
}
```

The host controls which files are available. Mark looks up the exact key
(`.bib` or `.bibtex` for BibTeX, `.json` for CSL-JSON) without opening files
or fetching URLs. A missing or invalid host source reports
`invalid_bibliography` at the start of the document. Conflicting keys across
sources get no link. Unknown keys in a declared bibliography produce
`unresolved_citation`. The original inline fences remain in `Document.fences`.
A leading `bibtex preview` or `csl-json preview` explicitly selects the
source-order list, including uncited records.


## Publication markup (Canonical v2)

- `:::figure url` and `:::math` directives use colon fences. Figures support
  `:alt:`, `:src:`, `:width:`, `:height:`, `:align:`, `:float:` (`top`,
  `bottom`, `block-start`, `block-end`, `snap-block`), `:label:` / `:name:`, and
  a Markdown caption body. Math supports `:label: eq:<id>` for flush-right
  equation numbers. A unique label on a figure, formula, theorem, or heading is
  a target for `@fig:`, `@eq:`, `@thm:`, or `@sec:` references (forward
  references supported).
- GFM table cells support `colspan`, `vmerge:start`, `vmerge:continue` and
  `nested-table` comments. Within a nested-table comment, write `<br>` between
  inner rows and escape inner pipes as `\|`. Tables can nest up to eight levels
  below the outer table.

### Canonical callouts and disclosures

Start a container on its own line and close it with at least as many colons.
Use a longer delimiter around nested blocks. Canonical callout kinds are
`:::note`, `:::tip`, `:::important`, `:::warning`, `:::caution`, and
`:::details`. Append `+` (initially open) or `-` (initially closed) directly to
the kind name for `<details>` disclosure state. Explicit titles accept both
`:::tip[Save]` and `:::tip Save` and parse inline Markdown, `<kbd>`, and
CriticMarkup with full diagnostic spans.

| Opening line | Tone / Default label |
| --- | --- |
| `:::note` | `note` / NOTE |
| `:::tip` | `tip` / TIP |
| `:::important` | `important` / IMPORTANT |
| `:::warning` | `warning` / WARNING |
| `:::caution` | `caution` / CAUTION |
| `:::details` | Collapsible disclosure (`<details>`) |

The contents of a closed disclosure remain present in the HTML. Apply the
publication controls above to exclude private material.

```markdown
::::details Keyboard shortcuts
:::tip[Save]
Press <kbd>Ctrl</kbd>+<kbd>S</kbd> to save the current file.
:::
::::
```

### Transitional dialect translator (`v2.0.0`)

External and retired v1 dialects are isolated outside the core parser in
`sorane_mark::dialect` (opt-in via `RenderOptions.dialect`, front matter
`dialect:`, or CLI `--dialect`):

- **Aozora Bunko (`aozora`)**: ruby (`漢字《かんじ》`, `｜親文字《よみ》`) and bouten (`《《傍点》》`) rewrite to `{親|よみ}` and `[傍点]{.em}`.
- **Zenn / Docusaurus (`zenn`)**: `:::info` / `:::message` → `:::note`, `:::danger` / `:::message alert` → `:::caution`, `:::hint` → `:::tip`, `:::attention` → `:::warning`.
- **MyST (`myst`)**: code/brace directives (`{figure}`, `{math}`, `{note}`) → colon form, `(label)=` → `{#label}`, `{ref}` role → `[Label](#id)`.
- **GitHub / Obsidian alerts (`gfm-alerts`)**: blockquote alerts (`[!NOTE]`, `[!WARNING]+ Title`) → `:::note` / `:::warning+[Title]`.
- **Obsidian (`obsidian`)**: wiki links (`[[Note#Heading|Label]]`) and embeds (`![[images/chart.png|120x80]]`) resolve via host `note_links` / `image_links` while preserving `[[term:...]]` / `[[req:...]]` and typed entity links; also enables `gfm-alerts`.
- **VFM (`vfm`)**: `[TOC]` → `:::toc`, `[[bibliography]]` / `{{bibliography}}` → `:::bibliography`, space-separated `![alt](src) {#fig:id}` → `![alt](src){#fig:id}`, plus Aozora ruby/bouten.

Pass `dialect: auto` (or `legacy-v1`) to enable all rules, or rewrite sources
permanently with `sorane-render migrate --from auto --in-place docs/`. See the
[Canonical soraneMark v2 Reference](canonical-v2-reference.md) for the complete
mapping table.

Inline `<kbd>` pairs around plain text on one line produce keyboard labels
such as `[Ctrl]+[S]` in the document, headings and table of contents. Mark
generates the HTML from the escaped label. Tags with attributes, incomplete
pairs and code examples stay literal.

### Prompts

Use a `prompt` fence for plain text a reader can paste into an assistant.
The optional `title="…"` labels the block. The renderer preserves the text and
escapes HTML. A host can offer a copy button on the rendered block.

~~~markdown
```prompt title="Compare two TLS observations"
List the negotiated key exchange group and the server authentication signature
for each connection. Mark any field that is missing from the output.
```
~~~

### Patch and subtitle previews

Use the `preview` flag to publish a unified patch or a text transcript.
Each fence accepts an optional `title="…"`.

~~~markdown
```diff preview title="Reception guide"
--- old.txt
+++ new.txt
@@ -1 +1 @@
-Bring your receipt.
+Bring your reception number.
```

```vtt preview title="Reception desk"
WEBVTT

00:01.000 --> 00:04.500
<v Clerk>Please keep your reception number.</v>
```
~~~

- `diff preview` and `patch preview` show unified hunks with separate old
  and new line numbers. Git file headers, metadata such as renames, and
  missing final newlines are shown. Combined merge diffs and Git binary
  patch payloads fall back to fenced source.
- `vtt preview` (also `webvtt preview`) and `srt preview` produce selectable
  text with time ranges, line breaks, and basic cue formatting. WebVTT voice
  names are shown as text. WebVTT style, region, and placement instructions
  apply to video playback and are skipped for the transcript.

These previews use the core Rust module and work with
`--no-default-features`. In Sites builds, enable native fences and supply
`sorane-render` to publish the HTML. A normal language fence without
`preview` stays a code block.

Format references include [Git patch format](https://git-scm.com/docs/diff-format#_generating_patch_text_with_p),
[WebVTT](https://www.w3.org/TR/webvtt/), and the
[Library of Congress description of SRT](https://www.loc.gov/preservation/digital/formats/fdd/fdd000569.shtml).

### Layout containers, definition lists, and code blocks

- **Definition lists**: Write a term line followed by `:   Definition` (1–4 spaces or tab after `:`, supporting multiple terms/definitions and indented continuation paragraphs or fenced code blocks) to emit `<dl class="sorane-dl">`. Notice `:::` container lines are never misparsed as definition markers.
- **Tabs (`:::tabs` / `:::tab`)**: Group `:::tab[Label]` children (mark a default tab with `:::tab[Label] active` or `default`). Tabs switch using pure CSS radio controls with zero JavaScript and expand all panels with headings automatically when printing.
- **Steps (`:::steps`)**: Wraps numbered instructions (`1. ...`) or section headings with timeline rails and numbered badges (`:::steps Title` optional).
- **Columns (`:::columns`) and Cards (`:::cards`)**: Arrange side-by-side content using either `:::column` blocks or `:::columnbreak` dividers (`cols=2|3|4`, allowlisted `ratio=2:1|1:2|3:2|2:3|3:1|1:3|1:2:1`, `align=start|center|stretch`), or responsive `:::card[Title]` grids. Use `:::lead`, `:::center`, and `:::align left|center|right` for hero statements and alignment without inline `style=` attributes.
- **Code fence enhancements**: Standard code fences accept `title="..."` (`filename="..."`), `hl="2,4-6"` or shorthand ```` ```rust{2,4-6} ```` / ```` ```rust {2,4-6} ````, `linenos` (`showLineNumbers`, `linenos=10`), and `start=N`.


## Syntax and rendering

- CommonMark blocks and inlines, plus pipe tables with alignment, task lists,
  strikethrough, and named footnotes with return links.
- Explicit heading IDs such as `## 手続 {#apply}` and stable, unique generated
  IDs. The heading inventory is in document order. Cross-references such as
  `@sec:apply` link to headings, including forward references. Unresolved
  references and references to duplicated explicit labels retain their source.
  (MyST `(review)=` labels, `` {ref}`...` `` roles, and Obsidian
  `[[#申請の流れ|手順]]` are handled by `--dialect myst` / `--dialect obsidian`.)
- GFM tables accept the Docs suffix markers `<!-- colspan:2 -->` and
  `<!-- vmerge:start -->` / `<!-- vmerge:continue -->`. The cells covered by
  a merge must be empty. Vertical continuations must match the start column
  and width within the same HTML row group.
- A standalone `:::toc` or `::: toc` paragraph (optional `depth=1..=6`) renders
  a table of contents linked to those heading IDs, including headings following
  the marker. (`[TOC]` is handled by `--dialect vfm`.)
- To read old manuscripts with a leading `word-bibliography` fence, build
  with `--features legacy-word-bibliography`. This optional importer is
  excluded from the default, compact and split builds. Without it, Mark
  omits the leading metadata from HTML, reports `invalid_bibliography` and
  retains the source in `Document.fences`. For migration, use a leading
  `csl-json preview` block with the old tags as entry IDs.
  Citations such as `[@knuth1984, p. 99]`, `[see -@knuth1984]`, narrative
  `@knuth1984`, and `{{cite:Tanaka:1041#12–15}}` link to numbered entries in
  `:::bibliography` or `::: bibliography 1041` (configurable with
  `citation_style`, `csl`, and `bibliography_sort`). Without a marker, the list
  follows the document when a citation resolves. Numbers follow source order,
  and locale suffixes use the same numeric style.
- Ruby using `{漢字|かんじ}` or double-sided `{親|上|下}` (`<rtc>`). Escape a
  pipe as `\|` inside a pipe table. `==highlight==`, `++underline++`,
  `^superscript^`, and `~subscript~` are also supported. (Aozora
  `漢字《かんじ》` / `｜親文字《よみ》` is handled by `--dialect aozora`.)
- `[25]{.tcy}` combines characters in vertical text, and `[傍点]{.em}` adds
  emphasis dots. Additional typography spans include `.warichu`, `.kaeriten`,
  `.okurigana`, `.tateten`, `.nobr`, `.horizontal`, `.smallcaps`, and
  `.dropcap`. Sites supplies CSS for `.sorane-*` spans; standalone consumers can
  style `.sorane-tcy` with `text-combine-upright: all` and `.sorane-emphasis`
  with `text-emphasis: filled dot`. (Aozora `《《傍点》》` is handled by
  `--dialect aozora`.)
- Callouts use `:::note`, `:::tip`, `:::important`, `:::warning`, `:::caution`,
  and `:::details` (with `+`/`-` fold suffixes such as `:::warning+[Title]`).
  `x-ibis-blocks` in the front matter can supply a title and tone for callouts
  without an explicit title. (Blockquote alerts such as `> [!WARNING] Title` are
  handled by `--dialect gfm-alerts`.)
- `[[term:id]]` and `[[term:id|label]]` resolve against a supplied glossary.
  Unresolved terms produce a visible label and a diagnostic.
- Inline `$…$`, display `$$…$$`, labeled `$$…$$ {#eq:id}`, and `math`, `latex`,
  or `tex` fences (plus `:::math`) render to MathML with document-wide
  `math_macros`. Invalid formulas produce escaped source and a diagnostic.
- Relative `.md` links become `.html`. Apart from the keyboard notation above,
  raw HTML is shown as text. Unsafe URL schemes are stripped while keeping
  the label. Markdown processing does not read files or make network requests.
- Recognized diagram and specification fences render using the Rust engines
  below. The document still contains their original source in its fence inventory.

## Typesetting and Paged Media (Vivliostyle and Typst)

All typesetting HTML and CSS enhancements are opt-in so default `RenderOptions::default()` and `StandaloneOptions::default()` output remains unchanged.

### Page breaks and named pages

Use single-line `:::pagebreak` directives and `:::page` containers for CSS Paged Media layout (omitted automatically in AI Markdown exports):

```markdown
:::pagebreak
:::pagebreak right
:::pagebreak left

:::page landscape
Wide table or diagram content.
:::

:::page colophon
Published by soraneMark.
:::
```

`:::pagebreak right` (`recto`) and `:::pagebreak left` (`verso`) emit `.sorane-pagebreak-right` / `.sorane-pagebreak-left`. `:::page cover` and `:::page colophon` add `role="doc-cover"` and `role="doc-colophon"`.

Additional Canonical v2 book and typesetting constructs include:

- **Section breaks (`:::section`)**: switch `@page` size, orientation, margin, or column count mid-document (`break=next-page|odd-page|even-page|continuous|next-column`, closed with `:::section end`).
- **Book divisions**: `:::frontmatter`, `:::mainmatter`, `:::appendix`, and `:::backmatter` emit `section[data-matter="..."]` and first-occurrence `data-matter-start="..."`.
- **Academic environments**: `:::theorem`, `:::lemma`, `:::proposition`, `:::corollary` (forward `@thm:`/`@lem:`/`@prop:`/`@cor:` links), `:::proof [Title]` (`.sorane-qed`), and `:::epigraph [Author]` (`<figure class="sorane-epigraph">`).
- **Page-edge floats**: `:float: snap-block` on `:::figure` directives.
- **Document options**: `math_macros`, `crossref_numbering: chapter`, and `hard_line_breaks: true` in front matter.

### Inline paged footnotes and DPUB-ARIA sections

- Write inline footnotes with `text^[Inline *note* with link]` (escape with `\^[`); they desugar to standard footnotes supporting both `Endnotes` and `InlinePaged`. Named streams such as `[^en-*]` auto-separate into `<section class="sorane-endnotes" role="doc-endnotes">`.
- Set `footnotes = "inline-paged"` (aliases `"paged"`, `"inline"`) in `RenderOptions` or pass `--inline-footnotes` to emit `<span class="footnote" role="doc-footnote">` inline at reference positions for `float: footnote` engines such as Vivliostyle.
- Set `sectionize = true` or pass `--sectionize` to wrap headings in nested `<section class="levelN">` elements, attach `role="doc-toc"` / `role="doc-bibliography"`, and mark cross-reference links with `class="sorane-xref"`.

### Vivliostyle and Web Publication Manifest export

Configure multi-chapter publications under `[publication]` (and optional `[prepress]` for `bleed`, `marks`, `marks_style`, `imposition`, `binding`, `signature_pages`, `collation_marks`, `color_bars`, `page_info`, `pdf_standard`, and `cmyk_profile`) in `sorane-mark.toml`:

```toml
[publication]
title = "Technical Handbook"
author = "sorane"
lang = "ja"
size = "B5"
margin = "18mm 16mm"
writing_mode = "horizontal" # or "vertical"
entries = ["chapter1.md", "chapter2.md"]
toc = true
toc_title = "目次"
output = "handbook.pdf"
spread = true
inline_footnotes = true
sectionize = true
target_counter_pages = true
```

Run `sorane-render --vivliostyle --out-dir dist/ docs/` (or `--webpub`) to emit chapter HTMLs linked to a shared layered stylesheet (`sorane-mark.css` with `@layer sorane-base`), `toc.html`, `publication.json` (W3C Web Publication Manifest), and `vivliostyle.config.js`.

### Pure-Rust Typst export

Use `export_typst` (zero optional features required) or `sorane-render --typst` to convert soraneMark documents directly into `.typ` source files with headings/labels, ruby, emphasis dots, callouts, tables, inline `#footnote[...]`, `#outline()`, and `#pagebreak()`.

