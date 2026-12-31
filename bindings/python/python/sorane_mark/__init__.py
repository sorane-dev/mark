# SPDX-License-Identifier: MIT OR Apache-2.0
"""Python interface for sorane-mark.

Uses the compiled PyO3 extension (`sorane_mark._native`) when installed, and
transparently falls back to the `sorane-render` CLI binary (configured via
`SORANE_RENDER_BIN` or `PATH`) otherwise.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import tempfile
from typing import Any, Literal, Optional

try:
    from . import _native  # type: ignore[attr-defined]
except ImportError:  # pragma: no cover - CLI fallback when native wheel is not built
    _native = None

Audience = Literal["external", "internal"]
LintProfile = Literal["gov-accessible", "agent-skill", "madr", "standards"]

__all__ = [
    "SoraneMarkError",
    "backend",
    "render",
    "lint",
    "chunk",
    "export_ai_markdown",
    "extract_specs",
    "verify_decisions",
    "diff_specs",
]


class SoraneMarkError(RuntimeError):
    """Raised when sorane-mark rejects an input or fails to execute."""


def backend() -> Literal["native", "cli"]:
    """Return the active execution backend."""
    return "native" if _native is not None else "cli"


def _find_cli() -> str:
    env_bin = os.environ.get("SORANE_RENDER_BIN")
    if env_bin:
        return env_bin
    found = shutil.which("sorane-render")
    if found:
        return found
    raise SoraneMarkError(
        "sorane_mark native extension is not built and `sorane-render` was not found on PATH; "
        "build with `maturin develop` or set SORANE_RENDER_BIN"
    )


def _merge_render_options(
    options: Optional[dict[str, Any]],
    audience: Optional[Audience],
    highlight: Optional[bool] = None,
) -> dict[str, Any]:
    merged: dict[str, Any] = dict(options) if options else {}
    if audience is not None:
        merged["audience"] = audience
    if highlight is not None:
        merged["highlight_code"] = highlight
    return merged


def _run_cli(
    args: list[str],
    stdin_text: Optional[str] = None,
    options: Optional[dict[str, Any]] = None,
    allow_nonzero: bool = False,
) -> str:
    binary = _find_cli()
    tmp_path: Optional[str] = None
    cmd = [binary, "--no-config"]
    try:
        if options:
            with tempfile.NamedTemporaryFile(
                mode="w", suffix=".json", encoding="utf-8", delete=False
            ) as tmp:
                json.dump(options, tmp)
                tmp_path = tmp.name
            cmd.extend(["--options", tmp_path])
        cmd.extend(args)
        proc = subprocess.run(
            cmd,
            input=stdin_text,
            text=True,
            capture_output=True,
            check=False,
        )
        if proc.returncode != 0 and not allow_nonzero:
            raise SoraneMarkError(
                proc.stderr.strip() or f"sorane-render exited with status {proc.returncode}"
            )
        return proc.stdout
    finally:
        if tmp_path and os.path.exists(tmp_path):
            os.unlink(tmp_path)


def render(
    source: str,
    *,
    audience: Optional[Audience] = None,
    highlight: Optional[bool] = None,
    options: Optional[dict[str, Any]] = None,
) -> dict[str, Any]:
    """Render Markdown into HTML fragment, metadata, headings, fences, and diagnostics."""
    merged = _merge_render_options(options, audience, highlight)
    if _native is not None:
        return json.loads(_native.render_json(source, json.dumps(merged) if merged else None))
    out = _run_cli(["--json", "-"], stdin_text=source, options=merged)
    return json.loads(out)


def lint(
    source: str,
    *,
    profile: Optional[LintProfile] = None,
    audience: Optional[Audience] = None,
    options: Optional[dict[str, Any]] = None,
    lint_options: Optional[dict[str, Any]] = None,
) -> dict[str, Any]:
    """Lint Markdown and return structured diagnostics."""
    merged_opts = _merge_render_options(options, audience)
    merged_lint = dict(lint_options) if lint_options else {}
    if profile is not None:
        merged_lint["profile"] = profile
    if _native is not None:
        return json.loads(
            _native.lint_json(
                source,
                json.dumps(merged_opts) if merged_opts else None,
                json.dumps(merged_lint) if merged_lint else None,
            )
        )
    args = ["--lint-json"]
    if profile is not None:
        args.extend(["--lint-profile", profile])
    args.append("-")
    out = _run_cli(args, stdin_text=source, options=merged_opts, allow_nonzero=True)
    return json.loads(out)


def chunk(
    source: str,
    *,
    audience: Optional[Audience] = "external",
    max_chars: Optional[int] = None,
    overlap_chars: int = 0,
    max_heading_level: int = 6,
    repeat_table_headers: bool = True,
    attach_referenced_footnotes: bool = True,
    expand_structured_fences: bool = True,
    doc_id: Optional[str] = None,
    options: Optional[dict[str, Any]] = None,
) -> dict[str, Any]:
    """Split Markdown into audience-isolated, RAG-ready chunks.

    Defaults to `audience="external"` so internal-only and redacted blocks are
    excluded before chunking unless the caller explicitly requests `internal`.
    """
    merged_opts = _merge_render_options(options, audience)
    chunk_opts: dict[str, Any] = {
        "max_chars": max_chars,
        "overlap_chars": overlap_chars,
        "max_heading_level": max_heading_level,
        "repeat_table_headers": repeat_table_headers,
        "attach_referenced_footnotes": attach_referenced_footnotes,
        "expand_structured_fences": expand_structured_fences,
        "doc_id": doc_id,
    }
    if _native is not None:
        return json.loads(
            _native.chunks_json(
                source,
                json.dumps(merged_opts) if merged_opts else None,
                json.dumps(chunk_opts),
            )
        )
    args = ["--chunks-json", "--max-heading-level", str(max_heading_level)]
    if max_chars is not None:
        args.extend(["--max-chunk-chars", str(max_chars)])
    if overlap_chars:
        args.extend(["--chunk-overlap", str(overlap_chars)])
    if repeat_table_headers:
        args.append("--repeat-table-headers")
    if attach_referenced_footnotes:
        args.append("--attach-footnotes")
    if expand_structured_fences:
        args.append("--expand-fences")
    args.append("-")
    out = _run_cli(args, stdin_text=source, options=merged_opts)
    return json.loads(out)


def export_ai_markdown(
    source: str,
    *,
    audience: Optional[Audience] = "external",
    keep_front_matter: bool = False,
    expand_structured_fences: bool = True,
    options: Optional[dict[str, Any]] = None,
) -> str:
    """Export normalized, audience-filtered AI-ready Markdown."""
    merged_opts = _merge_render_options(options, audience)
    ai_opts = {
        "include_front_matter": keep_front_matter,
        "expand_structured_fences": expand_structured_fences,
    }
    if _native is not None:
        payload = json.loads(
            _native.export_ai_markdown_json(
                source,
                json.dumps(merged_opts) if merged_opts else None,
                json.dumps(ai_opts),
            )
        )
        return payload["markdown"]
    args = ["--ai-markdown"]
    if keep_front_matter:
        args.append("--keep-front-matter")
    if not expand_structured_fences:
        args.append("--no-expand-fences")
    args.append("-")
    return _run_cli(args, stdin_text=source, options=merged_opts)


def extract_specs(
    source: str,
    *,
    audience: Optional[Audience] = None,
    options: Optional[dict[str, Any]] = None,
) -> dict[str, Any]:
    """Extract typed semantic specification IR from Markdown."""
    merged_opts = _merge_render_options(options, audience)
    if _native is not None:
        return json.loads(
            _native.extract_specs_json(source, json.dumps(merged_opts) if merged_opts else None)
        )
    out = _run_cli(["--extract-specs-json", "-"], stdin_text=source, options=merged_opts)
    return json.loads(out)


def verify_decisions(
    source: str,
    *,
    audience: Optional[Audience] = None,
    options: Optional[dict[str, Any]] = None,
) -> dict[str, Any]:
    """Verify embedded FEEL decision tables and their test cases."""
    merged_opts = _merge_render_options(options, audience)
    if _native is not None:
        return json.loads(
            _native.verify_decision_tables_json(
                source, json.dumps(merged_opts) if merged_opts else None
            )
        )
    out = _run_cli(["--verify-decisions-json", "-"], stdin_text=source, options=merged_opts)
    return json.loads(out)


def diff_specs(
    before: str,
    after: str,
    *,
    audience: Optional[Audience] = None,
    options: Optional[dict[str, Any]] = None,
) -> dict[str, Any]:
    """Semantically diff two Markdown specification revisions."""
    merged_opts = _merge_render_options(options, audience)
    if _native is not None:
        return json.loads(
            _native.diff_specs_json(
                before, after, json.dumps(merged_opts) if merged_opts else None
            )
        )
    with tempfile.TemporaryDirectory(prefix="sorane-py-diff-") as tmpdir:
        before_path = os.path.join(tmpdir, "before.md")
        after_path = os.path.join(tmpdir, "after.md")
        with open(before_path, "w", encoding="utf-8") as f:
            f.write(before)
        with open(after_path, "w", encoding="utf-8") as f:
            f.write(after)
        out = _run_cli(["--diff", before_path, after_path], options=merged_opts)
        return json.loads(out)
