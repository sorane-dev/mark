# Domain Fences Compatibility Fixture

## Legal & Amendment

```amendment
title: Service Terms Update
items:
  - article: 第1条
    before: 平日に限り利用できる。
    after: 年中無休で利用できる。
    note: 24時間対応
```

```egov-law preview
<?xml version="1.0" encoding="UTF-8"?>
<Law>
  <LawBody>
    <LawTitle>Sample Law</LawTitle>
    <MainProvision>
      <Article Num="1">
        <ArticleTitle>第1条</ArticleTitle>
        <Paragraph Num="1">
          <ParagraphNum>1</ParagraphNum>
          <ParagraphSentence>
            <Sentence>This provision applies cleanly.</Sentence>
          </ParagraphSentence>
        </Paragraph>
      </Article>
    </MainProvision>
  </LawBody>
</Law>
```

## Regex Railroad

```regex preview alt="Semantic version"
/^(?P<major>\\d+)\\.(?P<minor>\\d+)\\.(?P<patch>\\d+)$/
```

## Infrastructure & Security

```tfplan preview
{
  "terraform_version": "1.9.5",
  "resource_changes": [
    {
      "address": "aws_s3_bucket.assets",
      "mode": "managed",
      "type": "aws_s3_bucket",
      "name": "assets",
      "change": {
        "actions": ["create"],
        "before": null,
        "after": { "bucket": "sorane-assets" },
        "after_unknown": { "arn": true }
      }
    }
  ]
}
```

```k8s preview
apiVersion: apps/v1
kind: Deployment
metadata:
  name: web
  namespace: prod
spec:
  replicas: 2
  template:
    spec:
      containers:
        - name: app
          image: ghcr.io/example/web:1.2.3
          resources:
            limits:
              memory: 256Mi
```

```csp preview
Content-Security-Policy: default-src 'self'; object-src 'none'; base-uri 'self'; frame-ancestors 'none'
```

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
www IN A 192.0.2.10
```

## Server, Containers & Web Crawl

```dockerfile preview
FROM rust:1.96-slim AS builder
WORKDIR /app
RUN cargo build --release

FROM gcr.io/distroless/cc-debian12:nonroot
USER nonroot
COPY --from=builder /app/target/release/app /app
HEALTHCHECK CMD ["/app", "--health"]
ENTRYPOINT ["/app"]
```

```systemd preview
[Unit]
Description=Sorane worker

[Service]
User=sorane
ExecStart=/usr/local/bin/sorane-worker
NoNewPrivileges=true
ProtectSystem=strict
PrivateTmp=true
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

```nginx preview
server {
    listen 443 ssl;
    server_name example.org;
    server_tokens off;
    ssl_protocols TLSv1.2 TLSv1.3;
    location /static/ {
        alias /var/www/static/;
    }
}
```

```robots preview
User-agent: *
Disallow: /admin/
Allow: /
Sitemap: https://example.org/sitemap.xml
```

```sitemap preview
<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
  <url>
    <loc>https://example.org/</loc>
    <lastmod>2026-12-15</lastmod>
    <changefreq>weekly</changefreq>
    <priority>1.0</priority>
  </url>
</urlset>
```
