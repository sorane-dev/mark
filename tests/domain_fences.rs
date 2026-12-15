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
