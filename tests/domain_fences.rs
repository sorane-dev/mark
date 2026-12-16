// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(all(feature = "specifications", feature = "grammars"))]

use sorane_mark::{
    DiagnosticKind, LintOptions, RenderOptions, Theme, lint, render, render_fence_svg,
};

#[test]
fn amendment_renders_japanese_after_first_diff_table_and_layouts() {
    let source = concat!(
        "```amendment source=full\n",
        "title: 利用規約改定 新旧対照表\n",
        "items:\n",
        "  - article: 第1条\n",
        "    before: 本サービスは月曜から金曜まで利用できる。\n",
        "    after: 本サービスは年中無休で利用できる。\n",
        "    note: 24時間化\n",
        "  - article: 第2条\n",
        "    before: \"\"\n",
        "    after: 緊急時は事前通知なく停止することがある。\n",
        "  - article: 第3条\n",
        "    before: 紙の申請書を郵送すること。\n",
        "    after: \"\"\n",
        "```\n",
    );

    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("class=\"amendment-preview\""));
    assert!(doc.html.contains("利用規約改定 新旧対照表"));
    // Japanese defaults to after-first column ordering (改正案 -> 現行).
    let after_th = doc.html.find(">改正案</th>").unwrap();
    let before_th = doc.html.find(">現行</th>").unwrap();
    assert!(after_th < before_th);
    assert!(
        doc.html
            .contains("<ins class=\"amendment-ins\">年中無休</ins>で")
    );
    assert!(
        doc.html
            .contains("<del class=\"amendment-del\">月曜から金曜ま</del>で")
    );
    assert!(doc.html.contains("（新設）"));
    assert!(doc.html.contains("（削除）"));
    assert!(doc.html.contains("24時間化"));
    assert!(doc.html.contains("Original amendment data"));

    // order=before-first, diff=false, bare sequence, and single-item forms
    let en_source = concat!(
        "```law-diff order=before-first diff=false\n",
        "- section: Sec. 1\n",
        "  before: Old rule\n",
        "  after: New rule\n",
        "```\n",
    );
    let en_doc = render(en_source, &RenderOptions::default()).unwrap();
    let cur_th = en_doc.html.find(">Current</th>").unwrap();
    let rev_th = en_doc.html.find(">Revised</th>").unwrap();
    assert!(cur_th < rev_th);
    assert!(!en_doc.html.contains("<ins"));
    assert!(!en_doc.html.contains("<del"));

    // Tree and source layouts
    let tree = render(
        "```amendment layout=tree\nbefore: 旧規定\nafter: 新規定\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(tree.html.contains("class=\"spec-preview\""));
    assert!(tree.html.contains("class=\"spec-section\""));

    let src_only = render(
        "```law-diff layout=source\nbefore: A\nafter: B\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(src_only.html.contains("before: A"));

    // Invalid empty input emits InvalidFence diagnostic.
    let bad = render("```amendment\nitems: []\n```\n", &RenderOptions::default()).unwrap();
    assert_eq!(bad.diagnostics.len(), 1);
    assert_eq!(bad.diagnostics[0].kind, DiagnosticKind::InvalidFence);
}

#[test]
fn egov_law_and_law_provision_render_xml_and_yaml_with_filtering() {
    let xml_source = concat!(
        "```egov-law preview article=1 source=full\n",
        "<Law>\n",
        "  <LawNum>令和六年法律第一号</LawNum>\n",
        "  <LawBody>\n",
        "    <LawTitle>デジタル手続法（例）</LawTitle>\n",
        "    <MainProvision>\n",
        "      <Chapter Num=\"1\">\n",
        "        <ChapterTitle>第一章 総則</ChapterTitle>\n",
        "        <Article Num=\"1\">\n",
        "          <ArticleCaption>（目的）</ArticleCaption>\n",
        "          <ArticleTitle>第一条</ArticleTitle>\n",
        "          <Paragraph Num=\"1\">\n",
        "            <ParagraphNum/>\n",
        "            <ParagraphSentence><Sentence>この法律は、<Ruby>手続<Rt>てつづき</Rt></Ruby>のオンライン化を定める。</Sentence></ParagraphSentence>\n",
        "            <Item Num=\"1\">\n",
        "              <ItemTitle>一</ItemTitle>\n",
        "              <ItemSentence><Sentence>申請の電子化</Sentence></ItemSentence>\n",
        "              <Subitem1 Num=\"1\">\n",
        "                <Subitem1Title>イ</Subitem1Title>\n",
        "                <Subitem1Sentence><Sentence>本人確認の実施</Sentence></Subitem1Sentence>\n",
        "              </Subitem1>\n",
        "            </Item>\n",
        "          </Paragraph>\n",
        "        </Article>\n",
        "        <Article Num=\"2\">\n",
        "          <ArticleCaption>（定義）</ArticleCaption>\n",
        "          <ArticleTitle>第二条</ArticleTitle>\n",
        "          <Paragraph Num=\"1\">\n",
        "            <ParagraphNum/>\n",
        "            <ParagraphSentence><Sentence>除外される条文。</Sentence></ParagraphSentence>\n",
        "          </Paragraph>\n",
        "        </Article>\n",
        "      </Chapter>\n",
        "    </MainProvision>\n",
        "  </LawBody>\n",
        "</Law>\n",
        "```\n",
    );

    let xml_doc = render(xml_source, &RenderOptions::default()).unwrap();
    assert!(xml_doc.diagnostics.is_empty(), "{:?}", xml_doc.diagnostics);
    assert!(xml_doc.html.contains("class=\"law-preview\""));
    assert!(xml_doc.html.contains("デジタル手続法（例）"));
    assert!(xml_doc.html.contains("令和六年法律第一号"));
    assert!(xml_doc.html.contains("第一章 総則"));
    assert!(xml_doc.html.contains("（目的）"));
    assert!(xml_doc.html.contains("第一条"));
    // Ruby reading <Rt> is stripped cleanly so text does not glue together.
    assert!(xml_doc.html.contains("手続のオンライン化を定める。"));
    assert!(!xml_doc.html.contains("手続てつづき"));
    assert!(xml_doc.html.contains("本人確認の実施"));
    // article=1 filtered out Article 2 from the rendered provision view (source=full keeps raw XML).
    let rendered_provision = xml_doc
        .html
        .split("<details class=\"spec-source\">")
        .next()
        .unwrap();
    assert!(!rendered_provision.contains("除外される条文"));
    assert!(xml_doc.html.contains("Original legal provision"));

    // DTD is strictly rejected.
    let dtd = render(
        "```egov-law preview\n<!DOCTYPE Law><Law><MainProvision><Article Num=\"1\"><Paragraph Num=\"1\"><ParagraphSentence><Sentence>x</Sentence></ParagraphSentence></Paragraph></Article></MainProvision></Law>\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert_eq!(dtd.diagnostics.len(), 1);
    assert_eq!(dtd.diagnostics[0].kind, DiagnosticKind::InvalidFence);

    // YAML law-provision in table and tree layouts
    let yaml_source = concat!(
        "```law-provision preview layout=table\n",
        "title: 社内規程\n",
        "articles:\n",
        "  - num: \"1\"\n",
        "    title: 第1条\n",
        "    caption: （適用範囲）\n",
        "    paragraphs:\n",
        "      - num: \"1\"\n",
        "        text: 全従業員に適用する。\n",
        "        items:\n",
        "          - title: (1)\n",
        "            text: 正社員\n",
        "```\n",
    );
    let table_doc = render(yaml_source, &RenderOptions::default()).unwrap();
    assert!(table_doc.html.contains("class=\"sorane-spec\""));
    assert!(table_doc.html.contains("全従業員に適用する。"));
    assert!(table_doc.html.contains("正社員"));
}

#[test]
fn regex_preview_renders_themed_railroad_svg_and_validates_syntax() {
    let source = "```regex preview alt=\"Date pattern\"\n/^(?P<year>\\d{4})-(?<month>0[1-9]|1[0-2])-(?:\\d{2})+?$/i\n```\n";
    let theme = Theme::from_yaml("colors:\n  primary: \"#2563eb\"\n  text: \"#0f172a\"\n").unwrap();

    let svg = render_fence_svg(
        "/^(?P<year>\\d{4})-(?<month>0[1-9]|1[0-2])-(?:\\d{2})+?$/i",
        "regex preview alt=\"Date pattern\"",
    )
    .unwrap()
    .unwrap();
    assert_eq!(svg.alt, "Date pattern");
    assert!(svg.svg.contains("<svg"));
    assert!(svg.svg.contains("group: year"));
    assert!(svg.svg.contains("group: month"));
    assert!(svg.svg.contains("flags: i"));
    assert!(svg.svg.contains("exactly 4"));
    assert!(svg.svg.contains("1 or more (lazy)"));

    let themed = sorane_mark::render_with_theme(source, &RenderOptions::default(), &theme).unwrap();
    assert!(themed.document.diagnostics.is_empty());
    assert!(
        themed
            .document
            .html
            .contains("class=\"diagram diagram--regex\"")
    );
    assert!(themed.document.html.contains("Regex source"));

    // Plain `regex` without `preview` stays an ordinary code block.
    let plain = render("```regex\n^[a-z]+$\n```\n", &RenderOptions::default()).unwrap();
    assert!(plain.html.contains("<code class=\"language-regex\">"));
    assert!(!plain.html.contains("diagram--regex"));

    // Unclosed group or character class produces InvalidFence diagnostic.
    let invalid = render("```regex preview\n(abc\n```\n", &RenderOptions::default()).unwrap();
    assert_eq!(invalid.diagnostics.len(), 1);
    assert_eq!(invalid.diagnostics[0].kind, DiagnosticKind::InvalidFence);

    // Missing alt triggers lint's missing-diagram-alt rule.
    let report = lint(
        "```regex preview\n[a-z]+\n```\n",
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    assert!(
        report
            .issues
            .iter()
            .any(|i| i.rule == "missing-diagram-alt")
    );
}

#[test]
fn tfplan_preview_renders_actions_diffs_masking_and_filters() {
    let plan_json = r#"{
  "format_version": "1.2",
  "terraform_version": "1.9.5",
  "resource_changes": [
    {
      "address": "aws_db_instance.main",
      "mode": "managed",
      "type": "aws_db_instance",
      "name": "main",
      "change": {
        "actions": ["update"],
        "before": { "instance_class": "db.t3.small", "password": "old-secret-value" },
        "after": { "instance_class": "db.t3.medium", "password": "new-secret-value" },
        "after_unknown": {},
        "before_sensitive": { "password": true },
        "after_sensitive": { "password": true }
      }
    },
    {
      "address": "aws_s3_bucket.logs",
      "mode": "managed",
      "type": "aws_s3_bucket",
      "name": "logs",
      "change": {
        "actions": ["delete", "create"],
        "before": { "bucket": "old-logs" },
        "after": { "bucket": "new-logs", "arn": null },
        "after_unknown": { "arn": true },
        "replace_paths": [["bucket"]]
      }
    },
    {
      "address": "aws_iam_role.unused",
      "mode": "managed",
      "type": "aws_iam_role",
      "name": "unused",
      "change": {
        "actions": ["delete"],
        "before": { "name": "unused" },
        "after": null
      }
    },
    {
      "address": "data.aws_caller_identity.current",
      "mode": "data",
      "type": "aws_caller_identity",
      "name": "current",
      "change": {
        "actions": ["no-op"],
        "before": { "account_id": "123456789012" },
        "after": { "account_id": "123456789012" }
      }
    }
  ],
  "output_changes": {
    "db_endpoint": {
      "actions": ["update"],
      "before": "old.db.internal",
      "after": null,
      "after_unknown": true,
      "before_sensitive": false,
      "after_sensitive": false
    }
  }
}"#;

    let fence = format!("```tfplan preview source=full\n{plan_json}\n```\n");
    let doc = render(&fence, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("Terraform plan (v1.9.5)"));
    assert!(
        doc.html
            .contains("0 to add, 1 to change, 1 to replace, 1 to destroy, 1 unchanged")
    );
    assert!(doc.html.contains("Destructive changes (2)"));
    assert!(doc.html.contains("aws_db_instance.main"));
    assert!(doc.html.contains("(sensitive value)"));
    let preview_only = doc
        .html
        .split("<details class=\"spec-source\"")
        .next()
        .unwrap();
    assert!(!preview_only.contains("new-secret-value"));
    assert!(doc.html.contains("(known after apply)"));
    assert!(doc.html.contains("(forces replacement)"));
    assert!(!doc.html.contains("data.aws_caller_identity.current</td>"));
    assert!(doc.html.contains("Original Terraform plan"));

    // mask=false reveals sensitive values; noop=true includes no-op resources
    let unmasked =
        format!("```terraform-plan preview mask=false noop=true layout=tree\n{plan_json}\n```\n");
    let unmasked_doc = render(&unmasked, &RenderOptions::default()).unwrap();
    assert!(unmasked_doc.html.contains("class=\"spec-preview\""));
    assert!(unmasked_doc.html.contains("new-secret-value"));
    assert!(
        unmasked_doc
            .html
            .contains("data.aws_caller_identity.current")
    );

    // action= filter
    let filtered = format!("```tfplan preview action=replace\n{plan_json}\n```\n");
    let filtered_doc = render(&filtered, &RenderOptions::default()).unwrap();
    assert!(filtered_doc.html.contains("aws_s3_bucket.logs"));
    assert!(!filtered_doc.html.contains("aws_db_instance.main"));

    // Bare tfplan stays code; invalid payload reports InvalidFence
    let bare = render("```tfplan\n{}\n```\n", &RenderOptions::default()).unwrap();
    assert!(bare.html.contains("<code class=\"language-tfplan\">"));

    let bad = render(
        "```tfplan preview\n{\"foo\": 1}\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert_eq!(bad.diagnostics.len(), 1);
    assert_eq!(bad.diagnostics[0].kind, DiagnosticKind::InvalidFence);
}

#[test]
fn k8s_preview_renders_multidoc_yaml_security_alerts_and_secret_masking() {
    let manifests = concat!(
        "```k8s preview source=full\n",
        "apiVersion: apps/v1\n",
        "kind: Deployment\n",
        "metadata:\n",
        "  name: web-api\n",
        "  namespace: prod\n",
        "spec:\n",
        "  replicas: 3\n",
        "  template:\n",
        "    spec:\n",
        "      containers:\n",
        "        - name: app\n",
        "          image: ghcr.io/example/web:latest\n",
        "          ports:\n",
        "            - containerPort: 8080\n",
        "          securityContext:\n",
        "            privileged: true\n",
        "          env:\n",
        "            - name: DB_PASSWORD\n",
        "              value: super-secret-pw\n",
        "---\n",
        "apiVersion: v1\n",
        "kind: Service\n",
        "metadata:\n",
        "  name: web-api\n",
        "  namespace: prod\n",
        "spec:\n",
        "  type: ClusterIP\n",
        "  ports:\n",
        "    - port: 80\n",
        "      targetPort: 8080\n",
        "---\n",
        "apiVersion: v1\n",
        "kind: Secret\n",
        "metadata:\n",
        "  name: api-keys\n",
        "  namespace: staging\n",
        "type: Opaque\n",
        "stringData:\n",
        "  API_TOKEN: tok_live_12345\n",
        "---\n",
        "apiVersion: rbac.authorization.k8s.io/v1\n",
        "kind: ClusterRole\n",
        "metadata:\n",
        "  name: admin-ish\n",
        "rules:\n",
        "  - apiGroups: [\"*\"]\n",
        "    resources: [\"pods\"]\n",
        "    verbs: [\"get\"]\n",
        "```\n",
    );

    let doc = render(manifests, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("Kubernetes manifests"));
    assert!(doc.html.contains("unpinned image"));
    assert!(doc.html.contains("privileged"));
    assert!(doc.html.contains("no resource limits"));
    assert!(doc.html.contains("hardcoded secret env"));
    assert!(doc.html.contains("wildcard RBAC"));
    assert!(doc.html.contains("********"));
    assert!(!doc.html.contains("super-secret-pw</td>"));
    assert!(!doc.html.contains("tok_live_12345</td>"));
    assert!(doc.html.contains("Original Kubernetes manifest"));

    // kind= and namespace= filtering + mask=false + layout=tree
    let filtered = manifests.replace(
        "```k8s preview source=full",
        "```kubernetes preview kind=Secret namespace=staging mask=false layout=tree",
    );
    let filtered_doc = render(&filtered, &RenderOptions::default()).unwrap();
    assert!(filtered_doc.html.contains("class=\"spec-preview\""));
    assert!(filtered_doc.html.contains("tok_live_12345"));
    assert!(!filtered_doc.html.contains("web-api"));

    let bare = render(
        "```k8s\napiVersion: v1\nkind: Pod\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(bare.html.contains("<code class=\"language-k8s\">"));

    let bad = render(
        "```k8s preview\nkind: ConfigMap\nmetadata:\n  name: missing-api\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert_eq!(bad.diagnostics.len(), 1);
    assert_eq!(bad.diagnostics[0].kind, DiagnosticKind::InvalidFence);
}

#[test]
fn csp_preview_analyzes_directives_risks_duplicates_and_report_only() {
    let source = concat!(
        "```csp preview source=full\n",
        "# Strict-ish header under migration\n",
        "Content-Security-Policy-Report-Only:\n",
        "  default-src 'self';\n",
        "  script-src 'nonce-abc123' 'unsafe-inline' 'unsafe-eval' self;\n",
        "  img-src * data:;\n",
        "  frame-ancestors 'none';\n",
        "  script-src 'self';\n",
        "```\n",
    );

    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("Content Security Policy (Report-Only)"));
    assert!(
        doc.html
            .contains("'unsafe-inline' ignored due to nonce/hash/strict-dynamic")
    );
    assert!(
        doc.html
            .contains("Unquoted keyword 'self' is treated as a hostname")
    );
    assert!(
        doc.html
            .contains("'unsafe-eval' permits dynamic code evaluation")
    );
    assert!(
        doc.html
            .contains("frame-ancestors is ignored in Report-Only headers")
    );
    assert!(
        doc.html
            .contains("Duplicate directive is ignored by browsers")
    );
    assert!(doc.html.contains("Consider setting object-src 'none'"));
    assert!(
        doc.html
            .contains("Consider setting base-uri 'self' or 'none'")
    );
    assert!(doc.html.contains("Original CSP header"));

    // directive= filter and tree layout
    let filtered = render(
        "```csp preview directive=script-src layout=tree\ndefault-src 'self'; script-src 'unsafe-inline'\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(filtered.html.contains("class=\"spec-preview\""));
    assert!(filtered.html.contains("script-src"));
    assert!(!filtered.html.contains("<summary>default-src</summary>"));

    let bare = render(
        "```csp\ndefault-src 'self'\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(bare.html.contains("<code class=\"language-csp\">"));

    let bad = render(
        "```csp preview\n# comment only\n   \n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert_eq!(bad.diagnostics.len(), 1);
    assert_eq!(bad.diagnostics[0].kind, DiagnosticKind::InvalidFence);
}

#[test]
fn dns_preview_parses_zonefile_multiline_soa_spf_dmarc_and_cname_conflicts() {
    let zone = concat!(
        "```dns preview source=full\n",
        "$ORIGIN example.com.\n",
        "$TTL 1h\n",
        "@ IN SOA ns1.example.com. hostmaster.example.com. (\n",
        "    2026121501 ; serial\n",
        "    1h         ; refresh\n",
        "    15m        ; retry\n",
        "    2w         ; expire\n",
        "    300        ; minimum\n",
        ")\n",
        "     IN NS  ns1.example.com.\n",
        "@    IN CNAME target.example.net.\n",
        "www  300 IN A 192.0.2.10\n",
        "     IN AAAA 2001:db8::10\n",
        "@    IN TXT \"v=spf1 include:a.example include:b.example include:c.example include:d.example include:e.example include:f.example include:g.example include:h.example include:i.example include:j.example include:k.example +all\"\n",
        "_dmarc IN TXT \"v=DMARC1; p=none; rua=mailto:dmarc@example.com\"\n",
        "default._domainkey IN TXT \"v=DKIM1; k=rsa; p=\"\n",
        "```\n",
    );

    let doc = render(zone, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("DNS zone (example.com.)"));
    assert!(doc.html.contains("ns1.example.com. (serial 2026121501)"));
    assert!(doc.html.contains("www.example.com."));
    assert!(doc.html.contains("192.0.2.10"));
    assert!(doc.html.contains("2001:db8::10"));
    assert!(doc.html.contains("CNAME at zone apex violates RFC 1034"));
    assert!(doc.html.contains("CNAME cannot coexist with other records"));
    assert!(
        doc.html
            .contains("Exceeds 10 DNS lookup limit (11 lookups, RFC 7208)")
    );
    assert!(doc.html.contains("SPF '+all' permits any sender"));
    assert!(doc.html.contains("DMARC policy is p=none"));
    assert!(doc.html.contains("DKIM key revoked (empty p=)"));
    assert!(doc.html.contains("Original DNS zone"));

    // type= and name= filters + tree layout with zonefile alias
    let filtered = zone.replace(
        "```dns preview source=full",
        "```zonefile preview type=TXT name=dmarc layout=tree",
    );
    let filtered_doc = render(&filtered, &RenderOptions::default()).unwrap();
    assert!(filtered_doc.html.contains("class=\"spec-preview\""));
    assert!(filtered_doc.html.contains("_dmarc.example.com."));
    assert!(!filtered_doc.html.contains("www.example.com."));

    let bare = render(
        "```dns\nwww IN A 192.0.2.1\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(bare.html.contains("<code class=\"language-dns\">"));

    let include_err = render(
        "```dns preview\n$INCLUDE common.zone\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert_eq!(include_err.diagnostics.len(), 1);
    assert_eq!(
        include_err.diagnostics[0].kind,
        DiagnosticKind::InvalidFence
    );
}

#[test]
fn dockerfile_preview_parses_multistage_masks_secrets_and_audits_security() {
    let source = concat!(
        "```dockerfile preview source=full\n",
        "# escape=`\n",
        "FROM ubuntu:latest AS builder\n",
        "ARG API_TOKEN=tok_secret_value\n",
        "ENV DB_PASSWORD=\"super_secret_pw\"\n",
        "RUN <<EOF\n",
        "FROM ignored-heredoc-line\n",
        "echo building\n",
        "EOF\n",
        "ADD https://example.org/tool.tar.gz /tmp/\n",
        "RUN curl -sSL https://example.org/install.sh | sh\n",
        "MAINTAINER old@example.org\n",
        "FROM alpine:3.20 AS runtime\n",
        "EXPOSE 8080\n",
        "CMD [\"/bin/app\"]\n",
        "```\n",
    );

    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("Dockerfile"));
    assert!(doc.html.contains("#1 (builder)"));
    assert!(doc.html.contains("#2 (runtime)"));
    assert!(doc.html.contains("Unpinned base image"));
    assert!(doc.html.contains("Remote ADD without checksum"));
    assert!(
        doc.html
            .contains("Pipes remote download directly into shell")
    );
    assert!(doc.html.contains("Deprecated MAINTAINER"));
    assert!(doc.html.contains("Final stage runs as root"));
    assert!(
        doc.html
            .contains("No HEALTHCHECK instruction in final stage")
    );
    assert!(doc.html.contains("********"));
    let preview_only = doc
        .html
        .split("<details class=\"spec-source\"")
        .next()
        .unwrap();
    assert!(!preview_only.contains("tok_secret_value"));
    assert!(!preview_only.contains("super_secret_pw"));
    assert!(!preview_only.contains("ignored-heredoc-line"));
    assert!(doc.html.contains("Original Dockerfile"));

    let unmasked = source.replace(
        "```dockerfile preview source=full",
        "```containerfile preview mask=false stage=runtime layout=tree",
    );
    let unmasked_doc = render(&unmasked, &RenderOptions::default()).unwrap();
    assert!(unmasked_doc.html.contains("Containerfile"));
    assert!(unmasked_doc.html.contains("#2 (runtime)"));
    assert!(
        !unmasked_doc
            .html
            .contains("<summary>#1 (builder)</summary>")
    );

    let bare = render(
        "```dockerfile\nFROM alpine:3.20\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(bare.html.contains("<code class=\"language-dockerfile\">"));

    let bad = render(
        "```dockerfile preview\nUNKNOWN_CMD foo\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert_eq!(bad.diagnostics.len(), 1);
    assert_eq!(bad.diagnostics[0].kind, DiagnosticKind::InvalidFence);
}

#[test]
fn systemd_preview_parses_repeated_keys_masks_env_and_audits_hardening() {
    let source = concat!(
        "```systemd preview source=full\n",
        "[Unit]\n",
        "Description=Example API daemon\n",
        "After=network.target\n",
        "\n",
        "[Service]\n",
        "Environment=APP_ENV=prod \"API_SECRET=very_secret_token\"\n",
        "ExecStart=relative/bin/server \\\n",
        "  --port 8080\n",
        "\n",
        "[Install]\n",
        "WantedBy=multi-user.target\n",
        "```\n",
    );

    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("Example API daemon"));
    assert!(doc.html.contains("Service runs as root"));
    assert!(doc.html.contains("Missing NoNewPrivileges=true"));
    assert!(
        doc.html
            .contains("ProtectSystem is not set to strict or full")
    );
    assert!(doc.html.contains("Missing PrivateTmp=true"));
    assert!(
        doc.html
            .contains("ExecStart must use an absolute executable path")
    );
    assert!(doc.html.contains("Inline secret in Environment="));
    assert!(doc.html.contains("********"));
    let preview_only = doc
        .html
        .split("<details class=\"spec-source\"")
        .next()
        .unwrap();
    assert!(!preview_only.contains("very_secret_token"));
    assert!(doc.html.contains("Original systemd unit"));

    let filtered = source.replace(
        "```systemd preview source=full",
        "```systemd-unit preview mask=false section=Service layout=tree",
    );
    let filtered_doc = render(&filtered, &RenderOptions::default()).unwrap();
    assert!(filtered_doc.html.contains("class=\"spec-preview\""));
    assert!(filtered_doc.html.contains("very_secret_token"));

    let bare = render(
        "```systemd\n[Unit]\nDescription=Raw\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(bare.html.contains("<code class=\"language-systemd\">"));

    let bad = render(
        "```systemd preview\nKeyWithoutSection=1\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert_eq!(bad.diagnostics.len(), 1);
    assert_eq!(bad.diagnostics[0].kind, DiagnosticKind::InvalidFence);
}

#[test]
fn nginx_preview_parses_blocks_and_flags_alias_traversal_and_legacy_tls() {
    let source = concat!(
        "```nginx preview source=full\n",
        "http {\n",
        "    upstream backend {\n",
        "        server 10.0.0.1:8080;\n",
        "    }\n",
        "    server {\n",
        "        listen 443 ssl;\n",
        "        server_name app.example.com;\n",
        "        ssl_protocols TLSv1 TLSv1.2;\n",
        "        add_header X-Frame-Options DENY;\n",
        "        location /static {\n",
        "            alias /var/www/static/;\n",
        "            autoindex on;\n",
        "            add_header Cache-Control no-store;\n",
        "        }\n",
        "        location /api/ {\n",
        "            proxy_pass http://internal.api.example:8080;\n",
        "        }\n",
        "    }\n",
        "    server {\n",
        "        listen 80;\n",
        "        server_name docs.example.com;\n",
        "        location / { return 200 ok; }\n",
        "    }\n",
        "}\n",
        "```\n",
    );

    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("Nginx configuration"));
    assert!(doc.html.contains("Legacy TLS/SSL protocol enabled"));
    assert!(doc.html.contains(
        "location without trailing '/' paired with alias ending in '/' enables path traversal"
    ));
    assert!(
        doc.html
            .contains("Directory listing enabled (autoindex on)")
    );
    assert!(
        doc.html
            .contains("location add_header overrides all parent add_header directives")
    );
    assert!(doc.html.contains("Upstream proxy_pass uses plaintext HTTP"));
    assert!(doc.html.contains("Original Nginx configuration"));

    let filtered = source.replace(
        "```nginx preview source=full",
        "```nginx preview server=docs layout=tree",
    );
    let filtered_doc = render(&filtered, &RenderOptions::default()).unwrap();
    assert!(filtered_doc.html.contains("docs.example.com"));
    assert!(
        !filtered_doc
            .html
            .contains("<summary>app.example.com</summary>")
    );

    let bare = render(
        "```nginx\nserver { listen 80; }\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(bare.html.contains("<code class=\"language-nginx\">"));

    let bad = render(
        "```nginx preview\nserver { listen 80;\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert_eq!(bad.diagnostics.len(), 1);
    assert_eq!(bad.diagnostics[0].kind, DiagnosticKind::InvalidFence);
}

#[test]
fn robots_preview_groups_agents_sitemaps_and_audits_rules() {
    let source = concat!(
        "```robots preview source=full\n",
        "# Shared group for search engines\n",
        "User-agent: Googlebot\n",
        "User-agent: Bingbot\n",
        "Disallow: /private/\n",
        "Crawl-delay: 5\n",
        "\n",
        "User-agent: *\n",
        "Disallow: /\n",
        "\n",
        "User-agent: Googlebot\n",
        "Disallow: /tmp/\n",
        "\n",
        "Sitemap: /relative-sitemap.xml\n",
        "Sitemap: https://example.org/sitemap.xml\n",
        "```\n",
    );

    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("robots.txt"));
    assert!(doc.html.contains("Googlebot, Bingbot"));
    assert!(
        doc.html
            .contains("Blocks all crawlers from the entire site")
    );
    assert!(doc.html.contains("Duplicate User-agent group"));
    assert!(doc.html.contains("Crawl-delay is non-standard"));
    assert!(
        doc.html
            .contains("Sitemap URL '/relative-sitemap.xml' must be absolute")
    );
    assert!(doc.html.contains("Original robots.txt"));

    let filtered = source.replace(
        "```robots preview source=full",
        "```robots-txt preview agent=Bingbot layout=tree",
    );
    let filtered_doc = render(&filtered, &RenderOptions::default()).unwrap();
    assert!(filtered_doc.html.contains("Googlebot, Bingbot"));
    assert!(!filtered_doc.html.contains("Disallow: /<"));

    let bare = render(
        "```robots\nUser-agent: *\nDisallow:\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(bare.html.contains("<code class=\"language-robots\">"));

    let bad = render(
        "```robots preview\n# empty\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert_eq!(bad.diagnostics.len(), 1);
    assert_eq!(bad.diagnostics[0].kind, DiagnosticKind::InvalidFence);
}

#[test]
fn sitemap_preview_renders_urlset_and_index_and_rejects_dtd() {
    let urlset = concat!(
        "```sitemap preview source=full\n",
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
        "  <url>\n",
        "    <loc>https://example.org/</loc>\n",
        "    <lastmod>2026-12-15</lastmod>\n",
        "    <changefreq>daily</changefreq>\n",
        "    <priority>1.0</priority>\n",
        "  </url>\n",
        "  <url>\n",
        "    <loc>http://other.example.net/old</loc>\n",
        "    <changefreq>sometimes</changefreq>\n",
        "    <priority>2.5</priority>\n",
        "  </url>\n",
        "  <url>\n",
        "    <loc>https://example.org/</loc>\n",
        "  </url>\n",
        "</urlset>\n",
        "```\n",
    );

    let doc = render(urlset, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("XML Sitemap"));
    assert!(doc.html.contains("Non-HTTPS URL in sitemap"));
    assert!(doc.html.contains("Duplicate &lt;loc&gt; entry"));
    assert!(doc.html.contains("Multiple hosts in single sitemap"));
    assert!(
        doc.html
            .contains("Unexpected &lt;changefreq&gt; value 'sometimes'")
    );
    assert!(
        doc.html
            .contains("Sitemap &lt;priority&gt; '2.5' must be between 0.0 and 1.0")
    );
    assert!(doc.html.contains("Original XML sitemap"));

    let index = render(
        "```sitemap preview host=cdn layout=tree\n<sitemapindex xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\"><sitemap><loc>https://cdn.example.org/s1.xml</loc><lastmod>2026-12-15</lastmod></sitemap><sitemap><loc>https://www.example.org/s2.xml</loc></sitemap></sitemapindex>\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(index.html.contains("XML Sitemap Index"));
    assert!(index.html.contains("https://cdn.example.org/s1.xml"));
    assert!(!index.html.contains("https://www.example.org/s2.xml"));

    let dtd = render(
        "```sitemap preview\n<!DOCTYPE urlset><urlset><url><loc>https://example.org/</loc></url></urlset>\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert_eq!(dtd.diagnostics.len(), 1);
    assert_eq!(dtd.diagnostics[0].kind, DiagnosticKind::InvalidFence);
}

#[test]
fn domain_fences_compatibility_fixture_renders_without_diagnostics() {
    let fixture = include_str!("fixtures/compatibility/domain-fences.md");
    let doc = render(fixture, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("class=\"amendment-preview\""));
    assert!(doc.html.contains("class=\"law-preview\""));
    assert!(doc.html.contains("class=\"diagram diagram--regex\""));
    assert!(doc.html.contains("Terraform plan (v1.9.5)"));
    assert!(doc.html.contains("Kubernetes manifests"));
    assert!(doc.html.contains("Content Security Policy"));
    assert!(doc.html.contains("DNS zone (example.org.)"));
    assert!(doc.html.contains("Dockerfile"));
    assert!(doc.html.contains("Sorane worker"));
    assert!(doc.html.contains("Nginx configuration"));
    assert!(doc.html.contains("robots.txt"));
    assert!(doc.html.contains("XML Sitemap"));
}

#[test]
fn domain_fences_example_renders_without_diagnostics() {
    let example = include_str!("../examples/domain-fences.md");
    let doc = render(example, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("プラットフォーム利用規約 改定案"));
    assert!(doc.html.contains("情報システム管理規程"));
    assert!(doc.html.contains("class=\"diagram diagram--regex\""));
    assert!(doc.html.contains("Terraform plan (v1.9.5)"));
    assert!(doc.html.contains("Kubernetes manifests"));
    assert!(doc.html.contains("Content Security Policy"));
    assert!(doc.html.contains("DNS zone (example.org.)"));
    assert!(doc.html.contains("Dockerfile"));
    assert!(doc.html.contains("Sorane Render Service"));
    assert!(doc.html.contains("Nginx configuration"));
    assert!(doc.html.contains("robots.txt"));
    assert!(doc.html.contains("XML Sitemap"));
}

#[test]
fn all_examples_render_without_diagnostics() {
    let preview = include_str!("../examples/preview.md");
    let preview_doc = render(preview, &RenderOptions::default()).unwrap();
    assert!(
        preview_doc.diagnostics.is_empty(),
        "{:?}",
        preview_doc.diagnostics
    );
    assert!(preview_doc.html.contains("図書館の利用案内"));

    let pub_md = include_str!("../examples/publication-markup.md");
    let pub_doc = render(pub_md, &RenderOptions::default()).unwrap();
    assert!(pub_doc.diagnostics.is_empty(), "{:?}", pub_doc.diagnostics);
    assert!(
        pub_doc
            .html
            .contains("<ruby>電子申請<rt>でんししんせい</rt></ruby>")
    );
    assert!(pub_doc.html.contains("<math"));
    assert!(pub_doc.html.contains("Knuth"));

    let diagrams_md = include_str!("../examples/diagrams-and-charts.md");
    let diagrams_doc = render(diagrams_md, &RenderOptions::default()).unwrap();
    assert!(
        diagrams_doc.diagnostics.is_empty(),
        "{:?}",
        diagrams_doc.diagnostics
    );
    assert!(
        diagrams_doc
            .html
            .contains("alt=\"Monthly request volume chart\"")
    );
    assert!(diagrams_doc.html.contains("Catalog API"));
    assert!(diagrams_doc.html.contains("SEC001"));
}
