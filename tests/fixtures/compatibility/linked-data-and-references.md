```bibtex preview
@book{Guide,
  author = {Tanaka, Aki},
  title = {公開データ手引き},
  year = {2026},
  publisher = {Sorane Press}
}
@article{Survey,
  author = {Sato, Ken},
  title = {窓口調査},
  journal = {Open Data Studies},
  year = {2025},
  volume = {7},
  pages = {25--31},
  doi = {10.1000/012}
}
```

手引き {{cite:Guide#12; Survey}} を確認します。

## RDF データ

```turtle preview base=https://example.org/records/ title="配布メタデータ"
@prefix schema: <https://schema.org/> .
<desk> schema:name "受付"@ja ;
  schema:contactPoint [ schema:description "<script>入力例</script>" ; schema:name "窓口"@ja ] .
```

```ntriples preview
<https://example.org/desk> <https://schema.org/name> "受付"@ja .
```

```ttl preview view=skos lang=ja-JP
@prefix skos: <http://www.w3.org/2004/02/skos/core#> .
@prefix ex: <https://example.org/> .
ex:desk a skos:Concept ; skos:prefLabel "Desk"@en, "窓口"@ja ;
  skos:definition "手続を案内する場所"@ja ; skos:broader ex:access .
ex:access skos:prefLabel "利用案内"@ja .
```

## 端末出力

```ansi preview cols=42 title="公開コマンドの出力"
\x1b[1;32m受付完了\x1b[0m <script>見本</script>
2件を保存
```

```asciicast preview at=0.6
{"version":3,"term":{"cols":30,"rows":4},"title":"処理の途中経過"}
[0.1,"o","\u001b[33m処理中\u001b[0m"]
[0.2,"r","35x5"]
[0.1,"i","private-input"]
[0.5,"o","\r\u001b[K完了"]
```

## 参考文献

::: bibliography
