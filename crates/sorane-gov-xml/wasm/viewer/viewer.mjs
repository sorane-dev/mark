// SPDX-License-Identifier: MIT OR Apache-2.0

const $ = (id) => document.getElementById(id);
const publicTrust = JSON.parse($("public-trust").textContent);
const fmt = new Intl.NumberFormat("ja-JP");
const when = new Intl.DateTimeFormat("ja-JP", { dateStyle: "medium", timeStyle: "long" });
const types = { xml: "XML", zip: "ZIP", pdf: "PDF" };
const checks = {
  match: ["一致", "ok"],
  mismatch: ["不一致", "bad"],
  unsupported: ["未対応", "unknown"],
  unavailable: ["確認できず", "unknown"],
};
const trust = {
  path_validated: ["パス検証済み", "ok"],
  rejected: ["信頼できず", "bad"],
  indeterminate: ["判定保留", "unknown"],
  not_evaluated: ["未評価", ""],
};
const revocation = {
  good: ["失効なし", "ok"],
  revoked: ["失効", "bad"],
  unknown: ["状態不明", "unknown"],
  not_checked: ["未確認", ""],
};
const coverage = {
  current_revision: ["現在のPDF改訂", ""],
  earlier_revision: ["過去の改訂（後続データあり）", "unknown"],
  unverified: ["範囲を確認できず", "unknown"],
};

let currentFile;
let generation = 0;
let worker;
let workerUrl;
let documents = [];
let pdfUrl;
let reportUrl;
let dragDepth = 0;

function element(tag, text, className) {
  const node = document.createElement(tag);
  if (text != null) node.textContent = text;
  if (className) node.className = className;
  return node;
}

function pill([text, state]) {
  const result = element("span", text, "pill");
  result.dataset.state = state;
  return result;
}

function row(table, name, value, note) {
  const result = element("div", null, "result-row");
  const description = element("dd");
  description.append(value);
  if (note) description.append(element("span", note, "message"));
  result.append(element("dt", name), description);
  table.append(result);
}

function checkRow(table, name, check) {
  row(table, name, pill(checks[check.status]), check.reason);
}

function card(title) {
  const result = element("article", null, "result-card");
  const table = element("dl", null, "result-rows");
  result.append(element("h3", title), table);
  return { result, table };
}

function listDetails(root, title, items, render, expanded = false) {
  const details = element("details", null, "result-details");
  details.open = expanded;
  const list = element("ul");
  for (const item of items) {
    const li = element("li");
    render(li, item);
    list.append(li);
  }
  details.append(element("summary", `${title}（${items.length}）`));
  if (items.length) details.append(list);
  root.append(details);
}

function timestampRow(table, stamp) {
  const path = stamp.certificate_path;
  const trusted = stamp.check.status === "match" && path?.status === "validated" && path.revocation === "good";
  const time = stamp.generation_time_unix_seconds;
  row(
    table, "タイムスタンプ",
    pill(trusted ? ["時刻を確認済み", "ok"] : stamp.check.status === "match" ? ["信頼未確定", "unknown"] : checks[stamp.check.status]),
    [time != null ? when.format(time * 1000) : "", stamp.check.reason, path?.reason].filter(Boolean).join("　"),
  );
}

function signerRows(view, signature) {
  const path = signature.certificate_path;
  row(view.table, "署名者の信頼", pill(trust[signature.signer_trust]), path?.reason);
  if (path) {
    row(view.table, "署名者の失効状態", pill(revocation[path.revocation]));
    row(view.table, "証明書の評価日時", when.format(path.verification_time_unix_seconds * 1000));
    if (path.chain.length) listDetails(view.result, "証明書パス", path.chain, (li, cert) => {
      li.textContent = cert.subject;
      li.title = cert.sha256;
    });
  }
  if (signature.matching_certificate_sha256) {
    row(view.table, "署名証明書 SHA-256", element("code", signature.matching_certificate_sha256));
  }
}

function xmlSignature(report, title) {
  const view = card(title);
  checkRow(view.table, "署名値", report.signature_value);
  const digests = report.references.map((reference) => reference.digest.status);
  const invalid = ["mismatch", "unavailable", "unsupported"].find((status) => digests.includes(status));
  const referenceStatus = invalid ?? (digests.length ? "match" : "unavailable");
  row(view.table, "参照データ", pill(checks[referenceStatus]));

  if (report.xades_signer_certificate) {
    checkRow(view.table, "XAdES証明書の結合", report.xades_signer_certificate);
  }
  signerRows(view, report);
  for (const stamp of report.timestamps ?? []) timestampRow(view.table, stamp);
  listDetails(view.result, "参照先とダイジェスト", report.references, (li, ref) => {
    const target = ref.target;
    const label = target?.kind === "document"
      ? "XML文書全体"
      : target?.kind === "package_entry"
        ? target.name
        : ref.uri || "参照先を特定できず";
    li.append(pill(checks[ref.digest.status]), element("span", label));
    if (target?.local_name) li.append(element("span", `（${target.local_name}）`));
    if (ref.excludes_containing_signature) li.append(element("span", "（署名要素を除く）"));
    if (ref.digest.reason) li.append(element("div", ref.digest.reason, "message"));
  }, true);
  return view.result;
}

function pdfSignature(report) {
  const view = card(`${report.document_timestamp ? "文書タイムスタンプ" : "PDF署名"} · オブジェクト ${report.object_id.join(" ")}`);
  checkRow(view.table, "署名と改訂データ", report.check);
  row(view.table, "署名の対象範囲", pill(coverage[report.coverage]));
  if (report.signed_revision_end != null) {
    row(view.table, "署名された改訂の末尾", `${fmt.format(report.signed_revision_end)} バイト`);
  }
  if (report.byte_range) row(view.table, "ByteRange", element("code", report.byte_range.join(" ")));
  if (report.sub_filter) row(view.table, "署名形式", report.sub_filter);
  if (!report.document_timestamp) signerRows(view, report);
  if (report.timestamp) timestampRow(view.table, report.timestamp);
  return view.result;
}

function showReport(result) {
  const body = $("report");
  if (result.verificationError) {
    body.append(element("p", "署名検証を実行できませんでした。", "alert"),
      element("p", result.verificationError, "message"));
    return;
  }
  if (result.usesPublicTrust) {
    body.append(element("p", `署名者の信頼設定　${publicTrust.label}`, "message"));
  }
  const report = result.report;
  if (result.kind === "zip") {
    const signatures = report.sources.flatMap(({ name, issued_document, signatures }) =>
      signatures.map((signature, index) => xmlSignature(signature,
        `${name} · ${issued_document ? "鑑XMLの署名" : "署名"} ${index + 1}`)));
    const scope = card("ZIP内のファイル");
    scope.table.remove();
    listDetails(scope.result, "署名との照合が一致したファイル", report.covered_entries,
      (li, file) => { li.textContent = file; }, true);
    listDetails(scope.result, "一致を確認していないファイル", report.uncovered_entries,
      (li, file) => { li.textContent = file; });
    body.append(scope.result, ...signatures);
    if (!signatures.length) body.append(element("p", "申請の構成情報XMLや、公文書の鑑XMLに検証対象の署名が見つかりませんでした。", "message"));
  } else {
    if (!report.length) body.append(element("p", "検証対象の署名が見つかりませんでした。", "message"));
    body.append(...report.map((signature, index) =>
      result.kind === "pdf" ? pdfSignature(signature) : xmlSignature(signature, signature.id || `XML署名 ${index + 1}`)));
  }
  const output = { file: currentFile.name, format: result.kind, report };
  if (result.usesPublicTrust) {
    output.trust_anchor_preset = {
      id: publicTrust.id,
      anchors: publicTrust.anchors.map(({ label, sha256, source }) => ({ label, sha256, source })),
    };
  }
  const download = new Blob([JSON.stringify(output, null, 2)], { type: "application/json" });
  reportUrl = URL.createObjectURL(download);
  $("export-report").href = reportUrl;
  $("export-report").hidden = false;
}

function showSelectedPreview() {
  const selected = documents[Number($("preview-select").value)];
  if (!selected?.html) return;
  const html = selected.html;
  const doctype = /^\s*<!doctype [^>]*>/i.exec(html)?.[0] ?? "";
  const policy = `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">`;
  const padding = selected.structured ? "<style>@media screen { body { padding: 14px; } }</style>" : "";
  $("preview-frame").srcdoc = doctype + policy + padding + html.slice(doctype.length);
  $("preview-frame").hidden = false;
}

function showPreview(result) {
  const message = $("preview-message");
  if (result.previewError) {
    message.textContent = `プレビューを作成できませんでした。 ${result.previewError}`;
    return;
  }
  if (result.kind === "pdf") {
    pdfUrl = URL.createObjectURL(new Blob([currentFile], { type: "application/pdf" }));
    $("pdf-open").href = pdfUrl;
    $("pdf-open").hidden = false;
    message.textContent = "PDF本体はブラウザーのPDFビューアで開けます。署名の対象範囲は署名検証の結果で確認できます。";
    return;
  }
  documents = result.preview?.documents ?? [];
  if (!documents.length) {
    message.textContent = "表示できるXML文書がありません。";
  } else {
    $("preview-select").replaceChildren(...documents.map((doc, index) => {
      const option = element("option", doc.path || currentFile.name);
      option.value = String(index);
      return option;
    }));
    $("preview-picker").hidden = result.kind !== "zip";
    showSelectedPreview();
  }
  for (const diagnostic of result.preview?.diagnostics ?? []) {
    message.append(element("p", diagnostic));
  }
}

function clearOutput() {
  for (const url of [pdfUrl, reportUrl]) {
    if (url) URL.revokeObjectURL(url);
  }
  pdfUrl = reportUrl = undefined;
  for (const key of ["export-report", "pdf-open"]) $(key).removeAttribute("href");
  for (const key of ["export-report", "pdf-open", "preview-picker", "preview-frame", "panes"]) $(key).hidden = true;
  $("preview-frame").removeAttribute("srcdoc");
  $("report").replaceChildren();
  $("preview-message").replaceChildren();
  documents = [];
}

function trustFiles(id) {
  return Array.from($(id).querySelectorAll('input[type="file"]'), (input) => Array.from(input.files));
}

const MiB = 1024 * 1024;
const limits = { xml: 4 * MiB, zip: 64 * MiB, pdf: 32 * MiB };
const labels = ["CERTIFICATE", "CERTIFICATE", "X509 CRL", "OCSP RESPONSE"];
const inputSizes = [64 * 1024, 64 * 1024, 16 * MiB, 16 * MiB];

function kindOf(bytes) {
  if (bytes[0] === 0x50 && bytes[1] === 0x4b
      && ((bytes[2] === 3 && bytes[3] === 4) || (bytes[2] === 5 && bytes[3] === 6))) return "zip";
  if (bytes.length === 5 && new TextDecoder().decode(bytes) === "%PDF-") return "pdf";
  return "xml";
}

async function readTrust(groups, budget, anchors = []) {
  if (anchors.length === 0 && groups.every((files) => files.length === 0)) return undefined;
  if (anchors.length + groups[0].length === 0) throw new Error("信頼設定には信頼アンカーが必要です。");
  const result = [];
  for (const [index, files] of groups.entries()) {
    const group = index === 0 ? anchors.map((anchor) => fromBase64(anchor.der)) : [];
    if (files.length + group.length > 32) throw new Error("信頼設定のファイルは各項目32件までです。");
    for (const der of group) budget.remaining -= der.length;
    for (const file of files) {
      const limit = Math.min(inputSizes[index], budget.remaining);
      if (!file.size || file.size > limit * 2 + 256) {
        throw new Error(`「${file.name}」は信頼設定のサイズ上限を超えています。`);
      }
      let bytes = new Uint8Array(await file.arrayBuffer());
      if (new TextDecoder().decode(bytes.subarray(0, 11)) === "-----BEGIN ") {
        const pem = new TextDecoder().decode(bytes).trim();
        const start = `-----BEGIN ${labels[index]}-----`;
        const end = `-----END ${labels[index]}-----`;
        if (!pem.startsWith(start) || !pem.endsWith(end)) {
          throw new Error(`「${file.name}」のPEM形式は ${labels[index]} が必要です。`);
        }
        bytes = fromBase64(pem.slice(start.length, -end.length).replace(/\s/g, ""));
      }
      if (!bytes.length || bytes.length > limit) {
        throw new Error(`「${file.name}」は信頼設定のサイズ上限を超えています。`);
      }
      budget.remaining -= bytes.length;
      group.push(bytes);
    }
    result.push(group);
  }
  return result;
}

function fromBase64(text) {
  return typeof Uint8Array.fromBase64 === "function"
    ? Uint8Array.fromBase64(text)
    : Uint8Array.from(atob(text), (char) => char.charCodeAt(0));
}

function stopWorker() {
  generation++;
  worker?.terminate();
  worker = undefined;
  if (workerUrl) URL.revokeObjectURL(workerUrl);
  workerUrl = undefined;
  $("cancel").hidden = true;
  $("verify").disabled = !currentFile;
}

async function verificationInput(file, time) {
  const signerFiles = trustFiles("signer-inputs");
  const tsaFiles = trustFiles("tsa-inputs");
  const requireRevocation = $("require-revocation").checked;
  const usesPublicTrust = $("use-public-trust").checked;
  const kind = kindOf(new Uint8Array(await file.slice(0, 5).arrayBuffer()));
  if (!file.size || file.size > limits[kind]) {
    throw new Error(file.size ? `ファイルの上限は ${limits[kind] / MiB} MiB です。` : "ファイルが空です。");
  }
  const bytes = new Uint8Array(await file.arrayBuffer());
  const input = { bytes, kind, time, requireRevocation, usesPublicTrust };
  try {
    const budget = { remaining: 32 * MiB };
    const signer = await readTrust(signerFiles, budget, usesPublicTrust ? publicTrust.anchors : []);
    const tsa = await readTrust(tsaFiles, budget);
    if (requireRevocation && !signer) {
      throw new Error("失効確認には文書署名者の信頼アンカーが必要です。");
    }
    Object.assign(input, { signer, tsa });
  } catch (error) {
    input.trustError = error.message;
  }
  return input;
}

async function verify() {
  stopWorker();
  clearOutput();
  const revision = generation;
  const requestedTime = $("verification-time").value;
  const time = Math.floor((requestedTime ? new Date(requestedTime).getTime() : Date.now()) / 1000);
  if (!Number.isSafeInteger(time) || time <= 0) {
    $("status").textContent = "検証日時は1970年以降の有効な日時を指定してください。";
    return;
  }

  $("status").textContent = "文書を読み込み、署名を確認しています…";
  $("cancel").hidden = false;
  $("verify").disabled = true;
  try {
    const input = await verificationInput(currentFile, time);
    if (generation !== revision) return;
    const workerCode = [
      $("engine").textContent, '\nconst embeddedWasm = "',
      $("engine-bytes").textContent.trim(), '";\n', $("engine-worker").textContent,
    ];
    workerUrl = URL.createObjectURL(new Blob(workerCode, { type: "text/javascript" }));
    worker = new Worker(workerUrl);
    worker.onmessage = ({ data: result }) => {
      if (generation !== revision) return;
      stopWorker();
      if (result.fatalError) {
        $("status").textContent = result.fatalError;
        return;
      }
      $("file-meta").textContent = `${types[result.kind]} · ${fmt.format(currentFile.size)} バイト`;
      $("panes").hidden = false;
      showReport(result);
      showPreview(result);
      $("status").textContent = result.verificationError ? "署名検証を実行できませんでした。" : "処理が完了しました。";
    };
    worker.onerror = (error) => {
      if (generation !== revision) return;
      stopWorker();
      $("status").textContent = `検証エンジンが処理を完了できませんでした。 ${error.message}`;
    };
    const transfer = [input.bytes, ...(input.signer ?? []).flat(), ...(input.tsa ?? []).flat()];
    worker.postMessage(input, transfer.map((bytes) => bytes.buffer));
  } catch (error) {
    if (generation !== revision) return;
    stopWorker();
    $("status").textContent = error.message;
  }
}

function openFile(file) {
  if (!file) return;
  currentFile = file;
  $("file-name").textContent = file.name;
  $("file-meta").textContent = `${fmt.format(file.size)} バイト`;
  verify();
}

function updateTrustSummary() {
  $("trust-summary").textContent = $("use-public-trust").checked ? publicTrust.label : "手動入力";
}

for (const anchor of publicTrust.anchors) {
  const item = element("li", anchor.label);
  for (const [label, url] of [["証明書", anchor.source], ["公表フィンガープリント", anchor.fingerprint_source]]) {
    const link = element("a", label);
    link.href = url;
    link.rel = "noopener noreferrer";
    link.target = "_blank";
    item.append(link);
  }
  item.append(element("code", anchor.sha256));
  $("preset-anchors").append(item);
}
updateTrustSummary();
$("use-public-trust").addEventListener("change", () => {
  updateTrustSummary();
  if (currentFile) verify();
});

$("document-file").addEventListener("change", ({ target }) => {
  openFile(target.files[0]);
  target.value = "";
});
$("verify").addEventListener("click", verify);
$("cancel").addEventListener("click", () => {
  stopWorker();
  $("status").textContent = "処理を中止しました。";
});
$("preview-select").addEventListener("change", showSelectedPreview);

const drop = $("drop-zone");
drop.addEventListener("dragenter", (event) => {
  event.preventDefault();
  if (++dragDepth === 1) drop.dataset.drag = "";
});
drop.addEventListener("dragleave", () => {
  if (--dragDepth <= 0) delete drop.dataset.drag;
});
document.addEventListener("dragover", (event) => {
  if (event.dataTransfer.types.includes("Files")) event.preventDefault();
});
document.addEventListener("drop", (event) => {
  if (!event.dataTransfer.files.length) return;
  event.preventDefault();
  dragDepth = 0;
  delete drop.dataset.drag;
  if (event.dataTransfer.files.length === 1) {
    openFile(event.dataTransfer.files[0]);
  } else {
    $("status").textContent = "一度に開ける文書は1件です。";
  }
});
