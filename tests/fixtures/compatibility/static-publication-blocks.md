## 公開前の変更

```diff preview title="受付文言の変更"
diff --git a/guide.txt b/guide.txt
index 25fc64f..ffc63d0 100644
--- a/guide.txt
+++ b/guide.txt
@@ -10,3 +10,4 @@ 受付手順
 申請フォーム
- 旧手順 <draft>
+ 新手順 <reviewed>
+ 受付番号を控える
 問い合わせ窓口
\ No newline at end of file
diff --git a/old.md b/new.md
similarity index 100%
rename from old.md
rename to new.md
```

## 説明映像の文字起こし

```vtt preview title="受付窓口の案内"
WEBVTT 受付

STYLE
::cue { color: yellow; }

REGION
id:main width:80%

NOTE 公開本文には表示しないメモ

opening
00:01.000 --> 00:04.500 align:start
<v 受付係>受付番号を控えてください。</v>
<ruby>受付<rt>うけつけ</rt></ruby> &amp; 確認

00:04.000 --> 00:05.125 region:main
<lang en><i>Review</i></lang> &lt;記録&gt;
```

```srt preview
1
00:00:03,500 --> 00:00:06,020
<b>次の画面</b>を開いてください。
<script>原文を文字で表示</script>
```
