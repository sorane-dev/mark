#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Build a checked public HTML/PDF bundle, or review edition differences."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

CHECKER = Path(__file__).with_name("check-publication.py")
REFERENCE_RULES = {
    "broken-fragment-link", "broken-relative-link", "unresolved-reference",
    "unresolved-entity-ref", "unresolved-policy-ref", "unresolved-clause-ref",
}


class PublicationError(Exception):
    """A diagnostic that is safe to report without outputting source material."""


def run(args, data=None):
    return subprocess.run(args, input=data, capture_output=True, check=False)


def render_args(args, options):
    command = [args.render, "--no-config", "--options", options]
    if args.include_dir:
        command.extend(["--include-dir", args.include_dir])
    return command


def build_review(args, source, stage):
    analyses = {}
    lint_results = {}
    for name, role in (("internal", "instructor"), ("external", "student")):
        options = stage / f"{name}.json"
        options.write_text(json.dumps({
            "audience": name, "manual_profile": role, "critic_markup": "accept",
        }), encoding="utf-8")
        command = render_args(args, options)
        result = run([*command, "--analyze-json", "-"], source)
        if result.returncode:
            raise PublicationError("Edition analysis failed.")
        analyses[name] = json.loads(result.stdout)
        result = run([*command, "--lint-json", "-"], source)
        if result.returncode not in (0, 1) or not result.stdout:
            raise PublicationError("Edition lint failed.")
        lint_results[name] = json.loads(result.stdout)["issues"]

    def located_items(analysis):
        for name, category in (
            ("headings", "section"), ("tables", "table"), ("images", "image"),
            ("fences", "fence"), ("links", "link"),
        ):
            for item in analysis[name]:
                kind = "figure" if name == "fences" and item["is_visual"] else category
                span = item["span"]
                yield (span["start"], kind), {
                    "kind": kind, "line": span["line"], "column": span["column"],
                }

    def issues_by_location(issues):
        findings = {}
        for issue in issues:
            rule = issue["rule"]
            if rule == "render-diagnostic" and "(unresolved_reference)" in issue["message"]:
                rule = "unresolved-reference"
            if rule in REFERENCE_RULES:
                line, column = issue["line"], issue["column"]
                findings[rule, line, column] = {"rule": rule, "line": line, "column": column}
        return findings

    internal = dict(located_items(analyses["internal"]))
    public = dict(located_items(analyses["external"]))
    private_links = issues_by_location(lint_results["internal"])
    public_links = issues_by_location(lint_results["external"])
    return {
        "version": 1,
        "removed_items": [internal[key] for key in sorted(internal.keys() - public.keys())],
        "new_reference_issues": [
            public_links[key] for key in sorted(public_links.keys() - private_links.keys(),
                                               key=lambda item: (item[1], item[2], item[0]))
        ],
    }


def publish(args, source):
    output = args.output.absolute()
    if output.exists() or output.is_symlink():
        raise PublicationError("The publication output directory already exists.")
    with TemporaryDirectory(prefix=".mark-public-", dir=output.parent) as scratch:
        stage = Path(scratch)
        options = stage / "options.json"
        options.write_text(json.dumps({
            "audience": "external", "manual_profile": "student", "critic_markup": "accept",
        }), encoding="utf-8")
        command = render_args(args, options)
        lint = run([*command, "--lint-json", "--deny-warnings", "-"], source)
        if lint.returncode:
            try:
                issues = json.loads(lint.stdout)["issues"]
            except (KeyError, ValueError):
                issues = []
            for issue in issues:
                print(f"line {issue['line']}:{issue['column']} [{issue['rule']}]", file=sys.stderr)
            raise PublicationError("Public edition lint failed.")

        result = run([
            *command, "--standalone", "--target-counter-pages", "--no-print-link-urls",
            "--page-size", args.page_size, "-",
        ], source)
        if result.returncode or not result.stdout:
            raise PublicationError("Public edition rendering failed.")
        bundle = stage / "bundle"
        bundle.mkdir()
        html = bundle / "document.html"
        pdf = bundle / "document.pdf"
        report = bundle / "layout.json"
        html.write_bytes(result.stdout)
        rendered = run([
            args.typeset, "--auto-fonts", "--pdf-standard", "pdf-ua1", "--strict-layout",
            "--layout-report", report, "-o", pdf, html,
        ])
        if rendered.returncode:
            raise PublicationError("Native PDF rendering failed.")
        check = run([sys.executable, CHECKER, "--policy", args.policy, html, pdf, report])
        if check.returncode:
            # The checker reports only controlled finding names and deny-file line numbers.
            sys.stderr.buffer.write(check.stderr)
            raise PublicationError("Publication checks failed.")

        layout = json.loads(report.read_text(encoding="utf-8"))
        if output.exists() or output.is_symlink():
            raise PublicationError("The publication output directory already exists.")
        bundle.rename(output)
    print(f"Published {len(layout['pages'])} page(s) to {output}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="operation", required=True)
    export = commands.add_parser("export", help="create a validated public publication bundle")
    review = commands.add_parser("review", help="emit a location-only edition comparison")
    for command in (export, review):
        command.add_argument("source", type=Path)
        command.add_argument("--render", default="sorane-render", metavar="BIN")
        command.add_argument("--include-dir", type=Path, help="allow includes from an explicit directory")
    export.add_argument("--typeset", default="sorane-typeset", metavar="BIN")
    export.add_argument("--policy", required=True, type=Path)
    export.add_argument("--output", required=True, type=Path, help="new output directory, with an existing parent")
    export.add_argument("--page-size", default="A4")
    args = parser.parse_args()
    try:
        source = args.source.read_bytes()
        if args.operation == "export":
            publish(args, source)
        else:
            with TemporaryDirectory(prefix="mark-edition-review-") as scratch:
                report = build_review(args, source, Path(scratch))
                print(json.dumps(report, indent=2))
    except PublicationError as error:
        print(error, file=sys.stderr)
        return 1
    except (KeyError, OSError, ValueError):
        print("Could not complete the publication operation. Check paths and tooling.", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
