# Sorane Domain Fences Showcase

Preview this document with `sorane-preview` or render it with `sorane-render`:

```sh
cargo run --locked --features preview-server --bin sorane-preview -- --theme assets/themes/dark.yaml --watch examples/domain-fences.md
```

## 1. 新旧対照表 (`amendment` / `law-diff`)

```amendment source=full
title: プラットフォーム利用規約 改定案
items:
  - article: 第5条（営業時間）
    before: 本サービスは月曜から金曜まで提供する。
    after: 本サービスは年中無休で提供する。
    note: 24時間365日対応
  - article: 第12条（秘密保持）
    before: ""
    after: 当事者は秘密情報を第三者に開示してはならない。
    note: 条文新設
```

## 2. 法令条文 (`egov-law preview` / `law-provision preview`)

```egov-law preview article=1-2
<?xml version="1.0" encoding="UTF-8"?>
<Law>
  <LawBody>
    <LawTitle>情報システム管理規程</LawTitle>
    <MainProvision>
      <Article Num="1">
        <ArticleCaption>（目的）</ArticleCaption>
        <ArticleTitle>第1条</ArticleTitle>
        <Paragraph Num="1">
          <ParagraphNum>1</ParagraphNum>
          <ParagraphSentence>
            <Sentence>この規程は、情報資産の安全な運用に必要な事項を定める。</Sentence>
          </ParagraphSentence>
        </Paragraph>
      </Article>
      <Article Num="2">
        <ArticleCaption>（定義）</ArticleCaption>
        <ArticleTitle>第2条</ArticleTitle>
        <Paragraph Num="1">
          <ParagraphNum>1</ParagraphNum>
          <ParagraphSentence>
            <Sentence>この規程において、次の各号に掲げる用語の意義は、当該各号に定めるところによる。</Sentence>
          </ParagraphSentence>
          <Item Num="1">
            <ItemTitle>一</ItemTitle>
            <ItemSentence>
              <Sentence>「情報資産」とは、電磁的記録及びその管理基盤をいう。</Sentence>
            </ItemSentence>
          </Item>
        </Paragraph>
      </Article>
    </MainProvision>
  </LawBody>
</Law>
```

## 3. 正規表現レールロード図 (`regex preview`)

```regex preview alt="Release tag pattern"
/^v(?P<major>\d+)\.(?P<minor>\d+)\.(?P<patch>\d+)(?:-[a-z0-9.]+)?$/i
```

## 4. Terraform Plan (`tfplan preview`)

```tfplan preview
{
  "terraform_version": "1.9.5",
  "resource_changes": [
    {
      "address": "aws_db_instance.primary",
      "mode": "managed",
      "type": "aws_db_instance",
      "name": "primary",
      "change": {
        "actions": ["update"],
        "before": { "instance_class": "db.t4g.small", "password": "old" },
        "after": { "instance_class": "db.t4g.medium", "password": "new" },
        "before_sensitive": { "password": true },
        "after_sensitive": { "password": true }
      }
    }
  ]
}
```

## 5. Kubernetes マニフェスト (`k8s preview`)

```k8s preview
apiVersion: apps/v1
kind: Deployment
metadata:
  name: sorane-api
  namespace: production
spec:
  replicas: 2
  template:
    spec:
      containers:
        - name: api
          image: ghcr.io/sorane-dev/api:0.2.1
          ports:
            - containerPort: 8080
          resources:
            limits:
              memory: 256Mi
---
apiVersion: v1
kind: Service
metadata:
  name: sorane-api
  namespace: production
spec:
  type: ClusterIP
  ports:
    - port: 80
      targetPort: 8080
```

## 6. Content Security Policy (`csp preview`)

```csp preview
Content-Security-Policy:
  default-src 'self';
  script-src 'nonce-example123' 'strict-dynamic';
  style-src 'self';
  img-src 'self' data:;
  object-src 'none';
  base-uri 'self';
  frame-ancestors 'none'
```

## 7. DNS ゾーンファイル (`dns preview`)

```dns preview
$ORIGIN example.org.
$TTL 1h
@ IN SOA ns1.example.org. hostmaster.example.org. (
    2026121501
    1h
    15m
    2w
    300
)
     IN NS   ns1.example.org.
www  IN A    192.0.2.10
     IN AAAA 2001:db8::10
@    IN MX   10 mail.example.org.
@    IN TXT  "v=spf1 include:_spf.example.org -all"
```

## 8. Dockerfile (`dockerfile preview`)

```dockerfile preview
FROM rust:1.96-slim AS builder
WORKDIR /src
COPY . .
RUN cargo build --release

FROM gcr.io/distroless/cc-debian12:nonroot
USER nonroot
COPY --from=builder /src/target/release/sorane-render /usr/local/bin/sorane-render
HEALTHCHECK CMD ["/usr/local/bin/sorane-render", "--help"]
```

## 9. systemd Unit (`systemd preview`)

```systemd preview
[Unit]
Description=Sorane Render Service
After=network-online.target

[Service]
User=sorane
ExecStart=/usr/local/bin/sorane-render --stdin
NoNewPrivileges=true
ProtectSystem=strict
PrivateTmp=true
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

## 10. Nginx 設定 (`nginx preview`)

```nginx preview
http {
    server_tokens off;
    server {
        listen 443 ssl;
        server_name docs.example.org;
        ssl_protocols TLSv1.2 TLSv1.3;
        location /assets/ {
            alias /var/www/docs/assets/;
        }
    }
}
```

## 11. robots.txt & XML Sitemap (`robots preview`, `sitemap preview`)

```robots preview
User-agent: *
Disallow: /private/
Allow: /
Sitemap: https://docs.example.org/sitemap.xml
```

```sitemap preview
<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
  <url>
    <loc>https://docs.example.org/</loc>
    <lastmod>2026-12-15</lastmod>
    <changefreq>weekly</changefreq>
    <priority>1.0</priority>
  </url>
</urlset>
```
