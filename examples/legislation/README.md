# 法令・議案資料の組版見本

架空の法令を使って、soraneMark の Rust 組版エンジンで条文と新旧対照表を検証する。HTML と CSS を直接編集できる。法令の立案内容や官報の入稿形式は検証対象に含めない。

| 見本 | 確認する箇所 |
| --- | --- |
| [法律案の五点セット](bill.html) | 要綱、法律案、理由、新旧対照表、参照条文を横書き一枚にまとめた校正用見本。三十日と六十日の下線、条と号の折り返し |
| [公布文と条文](notice.html) | 縦書きで第九条の続きが条番号の下に入り込まないこと、二号の括弧と句読点 |
| [縦書き新旧対照表](comparison.html) | 改正後が上、改正前が下。第三項と〔新設〕の分量が違っても第二条の開始位置がそろうこと |

## 組版プロファイルを指定する

Markdown の先頭で次のように指定する。必須項目は `profile` だけ。指定を省いた文書は従来の設定で組む。

```yaml
---
typesetting:
  profile: jp-diet-bill
  writing_mode: vertical-rl
  grid: { characters: 48, lines: 13 }
  font: mincho
---
```

| 名前 | 既定の版面 |
| --- | --- |
| `jp-general` | A4 横書き、11pt |
| `jp-government` | A4 横書き、10.5pt、段落冒頭を一字下げ |
| `jp-diet-bill` | A4 縦書き、48字×13行。法律案本文の照合に使用 |
| `jp-amendment` | A4 縦書き、上下対照表の罫線を連続させる |
| `jp-gazette` | A4 縦書き、上下二段、段間に罫線 |
| `jp-book` | A5 縦書き、段落冒頭を一字下げ |
| `jp-report` | A4 横書き、段落の分割時に前後各3行を確保する設定 |

`.law.json` の最上位にも `"typesetting": {"profile": "jp-amendment"}` を置ける。縦組み用の字数と行数はそれぞれ1〜200。書字方向は `vertical` / `vertical-rl` または `horizontal` / `horizontal-tb`。書体は `mincho` / `gothic` で総称ファミリーを選ぶ。PDF には別途フォントファイルを渡す。

`sorane-typeset --profile` は文書内の typesetting 設定を指定したプロファイルの初期値に置き換える。方向は `--writing-mode` で上書きできる。HTML 出力では `sorane-render --standalone --typesetting-profile jp-book` を使う。こちらの `--profile` は従来のプロジェクト設定用。TOML では `[standalone.typesetting]`、WASM の `renderStandaloneHtml` ではオプションの `typesetting` に同じ設定を渡す。

### 校正時の検査

```sh
target/debug/sorane-typeset check --profile jp-diet-bill --font-regular "$FONT" \
  examples/legislation/amendment.law.json > layout.json
```

`check` は PDF を保存せず、JSON を出力する。欠落グリフ、縦組み新旧対照表の横組みへの切替、未解決の参照、組版の未収束があれば失敗する。通常出力でも `--strict-layout --layout-report layout.json` で同じ検査を指定できる。未対応の異体字シーケンス、版面に収まらない字数、縦組みの行のはみ出し、ページ末の見出し候補は警告に留める。見出しの判定は最終ページを除き、本文の最後のテキストが見出しかどうかを調べる。

プレビューでは PDF 出力と同じフォントを設定し、**Check layout** を押す。LSP は編集中に設定の誤りを `invalid-typesetting` として知らせる。ページ単位の検査にはプレビューか CLI を使う。

## 一つの原稿から五点セットを作る

[改正原稿](amendment.law.json)を編集する。CLI は拡張子 `.law.json` を認識する。標準入力は `--from legislation -` を指定する。既存の `publication.json` は引き続き WebPub として扱う。

```sh
cargo build -p sorane-typeset --features cli --bin sorane-typeset
FONT='/System/Library/Fonts/ヒラギノ明朝 ProN.ttc'
mkdir -p output/legislation
for d in vertical horizontal; do
  target/debug/sorane-typeset --font-regular "$FONT" --writing-mode "$d" \
    examples/legislation/amendment.law.json -o "output/legislation/$d.pdf"
done
for part in outline bill reason comparison references; do
  target/debug/sorane-typeset --font-regular "$FONT" --writing-mode vertical \
    --part "$part" examples/legislation/amendment.law.json -o "output/legislation/$part.pdf"
done
```

指定がなければ横書きで、五文書を各々改ページして出力する。個別出力でも全原稿を検査する。HTML が必要なら Rust API の `sorane_mark::legislation::render(source, None, WritingMode::Vertical)` を呼ぶ。書式は [legislation.css](../../assets/legislation.css) にあり、柱に文書名、下部に通しノンブルを出す。

| 原稿のフィールド | 反映先 |
| --- | --- |
| `law`、`citation` | 法律名と法令番号。例は「資料公開法」「令和五年法律第十二号」 |
| `reason`、`commencement` | 理由の本文と施行期日の一文。施行期日は要綱と附則で共用 |
| `clauses` | 掲載順に並べた条・項・号。参照条文には各要素の改正前の本文を出す |
| `article`、`paragraph`、`item` | 条名は「第十条」、項番号は整数、号は「一」など。項番号の 2 は改め文で「第二項」、本文で「２」となる。条の冒頭では項番号を省略できる |
| `heading`、`text` | 任意の見出しと本文。本文は共通の文字列と変更部分のオブジェクトを順番に並べる |
| `summary`、`instruction` | 変更単位の要綱文と任意の改め文。新設・削除、複数箇所の変更、同じ旧語句が複数ある場合は改め文を明記する |

例えば `"text": ["公開期間は", {"before":"三十日","after":"六十日"}, "とする。"]` と書くと、新旧双方の該当語句に傍線を引く。単一の置換で旧語句が一意なら改め文も組み立てる。空文字で片側の欠落を表し、一方の本文全体が空なら「〔新設〕」「〔削除〕」を出す。変更のある条について、原稿に収録した未変更の項・号も対照表に含める。HTML はエスケープする。

条・項・号の指定の重複、空欄、変更前後の同一、要綱の欠落をエラーにする。原稿には親条文を含め、正しい順番で記述する。条番号の繰下げ・繰上げ、条名自体の改正、複数法令の一括改正、要綱や理由との意味の一致、法令データベースとの突合は自動判定しない。

## 官報を想定した段組

[省令・告示・公告の例](gazette.html)では A4 を縦書き三段にし、上段に新旧対照表を配置している。右から左に組み、左端で次の段の右端に送る。段の途中で記事を区切るには次の記事に `break-before: column` を指定する。

```css
html { writing-mode: vertical-rl; line-break: strict; }
body {
  font-size: 10pt; line-height: 1.55;
  column-count: 3; column-gap: 18pt; column-rule: 0.6pt solid black;
  --sorane-characters-per-line: 23;
  --sorane-lines-per-column: 30;
}
```

字詰めは本文サイズを基準とした行長の上限。段の高さを超えない範囲で適用する。行取りは版面幅を指定行数で割り、各行の必要幅をその整数倍に切り上げる。ルビ、圏点や大きな文字は複数行分を使う。見出し前後の余白や表は独自の寸法を持つ。段数は最大16段で、各段の高さが48ptを下回らないよう調整する。

[Markdown の二段組見本](notice.md)のように、次のフロントマターを使える。縦書きでは `lines_per_page` を各段の行数に使う。段送りは `:::columnbreak` でも指定できる。

```yaml
---
writing_mode: vertical
font_size: 10pt
page_line_pitch: 1.55
columns: 3
column_separator: true
page_grid:
  chars_per_line: 23
  lines_per_page: 30
---
```

## HTML 見本から PDF を作る

リポジトリ直下で、日本語を収録した明朝体などのフォントを指定する。TTC の場合はファイル名の末尾に `:0` のようにフェイス番号を付けられる。

```sh
FONT='/System/Library/Fonts/ヒラギノ明朝 ProN.ttc'
mkdir -p output/legislation
for name in bill notice comparison gazette gazette-two continuous annotations; do
  cargo run -p sorane-typeset --features cli --bin sorane-typeset -- \
    --font-regular "$FONT" "examples/legislation/$name.html" \
    --dump-ir "output/legislation/$name.json" -o "output/legislation/$name.pdf"
done
```

## 条文の字下げ

「第九条」と全角一字分の空きを合わせて四字分とし、段落全体を四字下げて先頭行だけ四字戻す。第十一条などは実際のラベルの長さに合わせる。号は一字下げて開始し、折り返しを三字下げる。

```css
.article { margin-inline-start: 4em; text-indent: -4em; }
.item { margin-inline-start: 3em; text-indent: -2em; }
```

## 新旧対照表

縦書き文書で `table.sorane-vertical-comparison` を指定する。一つの `tr` に上側、下側の順で二つのセルを書く。対応の単位ごとに行を分け、変更箇所は `u` で囲む。対応関係や傍線は執筆者が指定する。通常の表は従来どおり横組みになる。

```html
<table class="sorane-vertical-comparison">
  <thead><tr><th>改正後</th><th>改正前</th></tr></thead>
  <tbody>
    <tr><td>第一条　<u>六十日</u>とする。</td><td>第一条　<u>三十日</u>とする。</td></tr>
  </tbody>
</table>
```

上下を等分し、罫線と内側の余白（4pt）を付ける。先頭行の二つのセルがともに `th` なら、続く段・ページで表頭を繰り返す。セル直下の複数の `p` に対応し、各行で分量の多い側に幅を合わせる。一段に収まる対応行はまとめて送り、一段を超える行は上下を同時に分け、先に終わった側を空ける。入れ子の表、画像、脚注、不正な結合範囲などは既存の横組み処理に戻る。ブラウザ印刷ではこの専用のページ処理は働かない。

[結合セルと注記の例](annotations.html) のように、共通見出しは `<th colspan="2">` で上下を貫く。片側に複数の対応行があるときは他方に `rowspan` を指定し、次の行では結合済みのセルを省く。上下の結合がともに終わるまでを一組として扱う。長い組はページをまたいで分割し、対になる行の送り幅をそろえる。表頭の繰り返しは結合のない先頭の二つの `th` に限る。

[国会提出資料を想定した例](continuous.html) と [官報を想定した二段組](gazette-two.html) は `<table class="sorane-vertical-comparison" data-rules="continuous">` を使う。対応行ごとの縦罫を省き、上端・中央・下端の横罫をつなぐ。表頭と上下を貫く共通見出しは囲む。既定は格子罫。表頭を中央に置くには `th { text-align: center; }` を指定する。

## 縦組みの注記

- Markdown に `資料（[図を含む]{.warichu}）` と書くと `資料（<span class="sorane-warichu">図を含む</span>）` になる。括弧は本文に書く。縦組みの sorane-typeset では本文の半分のサイズで右、左の順に二行に割る。分割位置は書記素の境界から禁則を考慮して選ぶ。一行の残りに収まらない短い注は丸ごと送り、一行の全長を超す長い注は複数に分ける。対象はプレーンテキスト。内部に要素がある場合は通常のインライン処理を使う。
- `<ruby>閲<rt>えつ</rt>覧<rt>らん</rt></ruby>` のように親文字と読みが一対一なら、対ごとに位置を決める。まとめて読みを指定した場合はグループとして配置する。
- 縦組みの圏点は空白、和文の括弧、句読点、中点類を除く。入れ子で `text-emphasis: none` を指定するとその範囲だけ解除する。

## 公刊物と罫線位置を比較する

Python 3 と Poppler の `pdftoppm` を使う。上記の PDF 出力後、次のコマンドで先頭の上下対照表を検査する。

```sh
python3 scripts/compare-legislation.py gazette-two output/legislation/gazette-two.pdf
python3 scripts/compare-legislation.py continuous output/legislation/continuous.pdf
```

基準は[官報第1853号本紙2頁](https://www.kanpo.go.jp/20261221/20261221h01853/pdf/20261221h018530002.pdf) と [厚生労働省の第217回国会提出資料の新旧対照条文](https://www.mhlw.go.jp/content/001399501.pdf) の PDF 2枚目。各コマンドに `--reference 保存した公刊物.pdf` を足すと、SHA-256 で版を確認して実測し直す。CI は公刊物をダウンロードせず、記録した測定値と IPA ゴシックで描画した見本を比較する。

長辺1800画素のグレースケール画像から、左右の端がそろった長い横罫を三本探す。上端・中央・下端の差は用紙高さの1%、右端は用紙幅の2%、上側の占める割合は0.5ポイントを許容する。これらは見本用の回帰テストの閾値である。左端は本文量によって変わるため差を報告するだけとする。文字の一致、字形、本文の行送り、下段の表、入稿条件は判定しない。

## 法律案の本文を段落から組み直す

[第217回国会に提出された特別弔慰金支給法改正案と理由](https://www.mhlw.go.jp/content/001399498.pdf) の5ページを対象とする。[版面の CSS](../../assets/jp-diet-bill.css) は A4、縦48字×13行、本文14.055pt。縦組みの段落、見出し、上下対照表のセルに `text-spacing-trim: space-all` を指定すると、行頭の始め括弧と連続約物を詰めず全角で組む。子段落で `normal` に戻せる。禁則は独立に指定できる。この見本では `line-break: normal` と均等割付を使い、1行だけの段落の続きも次ページに送れるようにした。

リポジトリ直下から実行する。Python 3、Poppler の `pdftotext` と `pdftoppm`、和文フォントを使う。

```sh
cargo build --locked -p sorane-typeset --features cli --bin sorane-typeset
FONT='/System/Library/Fonts/ヒラギノ明朝 ProN.ttc'
mkdir -p output/legislation
curl -fsSL https://www.mhlw.go.jp/content/001399498.pdf -o output/legislation/reference.pdf
python3 scripts/compare-legislation-body.py --font "$FONT" \
  --reference output/legislation/reference.pdf --output output/legislation
```

- 原本の SHA-256 を確認し、左右交互のノンブルを除いて縦行を右から順に読む。この資料専用の対応表で折り返しを解除し、条番号後などの全角空白を復元して30段落にまとめる。`bill-body.html` と `bill-body.pdf` は照合用。本文中の改行・改ページの指定はない。独立した「理由」だけは改ページを指定する。
- `bill-body.json` に各ページの行別字数、行軸の位置、行送り、行頭・行末、平均字送りの最大誤差を保存する。文字列と各行の字数は空白を除いて完全一致を求める。平均字送りの指標は各行の外接範囲の長さの差を字間数で割った値。行中の全グリフ位置の一致を意味しない。
- 原本の縦書きフォントに対する Poppler の座標を行軸と字枠の上端に換算し、組版結果の座標と比較する。原本を指定した場合は144dpiの画像でも各行の文字の上下端を比較する。字形やフォント自体、ノンブルの再現は評価対象外。
- CI では `--reference` を省き、[保存した試験データ](../../tests/fixtures/typesetting/bill-body.json) を使う。通常の文字を「字」に置き換え、約物や小書き文字など改行に関わる文字を残している。外部アクセスなしで同じ行割りとページ送りを検査する。出力名は `bill-body-masked.*`。閾値はこの見本向けの回帰検査用で、官公庁の提出要件ではない。

### もう一つの法律案との照合

同じコマンドに `--labour` を追加し、原本を使う場合は [厚生労働省の別の法律案](https://www.mhlw.go.jp/content/001438883.pdf) を `--reference` に渡す。対象は全29ページのうち2〜3ページ、4ページ冒頭の3行、29ページの理由の計35行。2〜4ページの本文をつなぎ、理由の前だけで改ページを指定する。行軸の位置が一つ目の原本から約0.5ptずれるため、行軸の許容差をこの試料だけ0.25ptから0.6ptに広げた。CI では[本文を伏せたデータ](../../tests/fixtures/typesetting/labour-body.json)を使う。

## 日付・条番号の縦中横と段の切れ目

[縦組み公告の見本](vertical-digits.html) は、同じページで日付、条番号、段落の段送りを確認できる。sorane-typeset で次の CSS を指定する。

```css
.date { text-combine-upright: digits 2; }
p { orphans: 2; widows: 2; }
```

- [縦中横](https://www.w3.org/TR/css-writing-modes-4/#text-combine-upright)の `digits` は既定で半角数字の1〜2桁を各1字分に収める。`digits 3`、`digits 4` も指定できる。上限を超える数字列は途中で分けず、通常の文字方向で組む。判定はテキストノード単位なので、数字の途中に傍線などのタグを挟まない。年号などを個別に指定するには `all`、自動処理を外すには `none` を使う。
- [段落の分割](https://www.w3.org/TR/css-break-3/#widows-orphans)では、縦組み本文の段末に `orphans` 行以上、次の段頭に `widows` 行以上を確保する。改ページ時も同じ。既定はともに2行で、1行ずつでもよい場合は両方に1を指定する。空の段でも指定を満たせない場合は、収まる行まで組んで先に進む。上下対照表の分割は対応行を優先する専用処理による。

## 行調整の範囲

横組み本文の `line-break: strict` は、連続約物や行頭括弧の空きを詰め、和文と半角英数字の間に四分アキを入れる。収まらないときは行末の句読点・閉じ括弧の余白を最大半角、次に和欧間の空きを必要な分だけ均等に減らす。なお収まらなければ改行する。縦組みでは行末約物を最大半角詰め、許可されたぶら下げを処理し、strict では追出しの前に和欧間の四分アキを必要な量だけ比例配分して詰める。固定幅の字取りが必要な場合、禁則処理や約物詰めで実際の字数が変わり得る点に注意する。

## 参照と検証範囲

- [W3C 日本語組版処理の要件](https://www.w3.org/TR/jlreq/) の行組版を参照。横組みの改行候補は ICU、縦組みの禁則は簡略化した文字クラスで処理する。両方向で句読点の直前、開き括弧の直後、連続する全角数字の間などを均等割付から除外する。全ての文字クラス間の空き量、追込み、追出しの優先順位を網羅してはいない。
- [個人情報保護委員会第352回議事録](https://www.ppc.go.jp/files/pdf/260318_gijiroku.pdf) に挙げられた五点の構成を採用。
- [官報第1853号本紙2頁](https://www.kanpo.go.jp/20261221/20261221h01853/pdf/20261221h018530002.pdf) の上下対照、傍線、対応位置を参照。見本の用紙サイズ、罫線、文字数は独自に設定した。
- `cargo test -p sorane-typeset --test legislation` で禁則、字下げ、均等割付、対照表の上下位置、長い改正条文の改ページを確認する。テストには IPA ゴシックまたは macOS のヒラギノ明朝が必要。
