# 法令・議案資料の組版見本

架空の法令を使って、soraneMark の Rust 組版エンジンで条文と新旧対照表を検証する。HTML と CSS を直接編集できる。法令の立案内容や官報の入稿形式は検証対象に含めない。

| 見本 | 確認する箇所 |
| --- | --- |
| [法律案の五点セット](bill.html) | 要綱、法律案、理由、新旧対照表、参照条文を横書き一枚にまとめた校正用見本。三十日と六十日の下線、条と号の折り返し |
| [公布文と条文](notice.html) | 縦書きで第九条の続きが条番号の下に入り込まないこと、二号の括弧と句読点 |
| [縦書き新旧対照表](comparison.html) | 改正後が上、改正前が下。第三項と〔新設〕の分量が違っても第二条の開始位置がそろうこと |

## PDF を作る

リポジトリ直下で、日本語を収録した明朝体などのフォントを指定する。TTC の場合はファイル名の末尾に `:0` のようにフェイス番号を付けられる。

```sh
FONT='/System/Library/Fonts/ヒラギノ明朝 ProN.ttc'
mkdir -p output/legislation
for name in bill notice comparison; do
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

上下を等分し、罫線と内側の余白（4pt）を付ける。次ページに収まる対応行はまとめて送る。一ページを超える行は上下を同時に改ページし、先に終わった側を空ける。セルの結合、ブロック段落、画像、脚注を含む表は横組みに戻る。継続ページの表頭反復、官報の多段割付と柱、段をまたぐ罫線の再現は未対応。ブラウザの印刷ではこの専用のページ処理は働かない。

## 参照と検証範囲

- [W3C 日本語組版処理の要件](https://www.w3.org/TR/jlreq/) の行組版を参照。横組みの改行候補は ICU、縦組みの禁則は簡略化した文字クラスで処理する。両方向で句読点の直前、開き括弧の直後、連続する全角数字の間などを均等割付から除外する。全ての文字クラス間の空き量、追込み、追出しの優先順位を網羅してはいない。
- [個人情報保護委員会第352回議事録](https://www.ppc.go.jp/files/pdf/260318_gijiroku.pdf) に挙げられた五点の構成を採用。
- [官報第1853号本紙2頁](https://www.kanpo.go.jp/20261221/20261221h01853/pdf/20261221h018530002.pdf) の上下対照、傍線、対応位置を参照。見本の用紙サイズ、罫線、文字数は独自に設定した。
- `cargo test -p sorane-typeset --test legislation` で禁則、字下げ、均等割付、対照表の上下位置、長い改正条文の改ページを確認する。テストには IPA ゴシックまたは macOS のヒラギノ明朝が必要。
