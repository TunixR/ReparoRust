"""Commit and PR-title checks: the Conventional Commit rules in CONTRIBUTING.md.

The types are below; the scopes are the `area: ...` labels of `.github/labels.yml`, plus `deps`
and `skills`.

Subcommands:
    check-commit <file>   commit-msg hook: validate a commit message.
    check-title <title>   CI: validate a PR title, which becomes the squash commit.

Only depends on PyYAML (run in CI with `uv run --no-project --with pyyaml`).
"""

import re
import sys
from collections.abc import Sequence
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
LABELS_FILE = REPO_ROOT / ".github" / "labels.yml"

TYPES = ("feat", "fix", "refactor", "perf", "test", "docs", "build", "ci", "chore", "revert")
AREA_PREFIX = "area: "
EXTRA_SCOPES = ("deps", "skills")

MAX_HEADER_LENGTH = 100  # hard limit; CONTRIBUTING.md asks for <= 72

HEADER_RE = re.compile(
    r"^(?P<type>[a-z]+)(?:\((?P<scope>[^()]*)\))?(?P<breaking>!)?: (?P<subject>.*)$"
)
# `Added ...` is rejected; acronyms and identifiers (`OTel`, `GuiAgent`, `S3`) are not.
CAPITALISED_WORD_RE = re.compile(r"[A-Z][a-z]+(?![A-Za-z0-9])")
# Git-generated messages that the commit-msg hook lets through.
GIT_GENERATED_RE = re.compile(r'^(Merge |Revert "|fixup! |squash! |amend! )')


def commit_scopes(labels_file: Path = LABELS_FILE) -> list[str]:
    """Every `area: <name>` label's name, plus `deps` and `skills`."""
    labels = yaml.safe_load(labels_file.read_text(encoding="utf-8"))
    areas = [
        label["name"].removeprefix(AREA_PREFIX)
        for label in labels
        if label["name"].startswith(AREA_PREFIX)
    ]
    return [*areas, *EXTRA_SCOPES]


def check_header(header: str, valid_scopes: Sequence[str]) -> list[str]:
    """Problems with a Conventional Commit header (`<type>(<scope>)!: <subject>`)."""
    match = HEADER_RE.match(header)
    if match is None:
        return [
            f"{header!r} is not `<type>(<area>)!: <summary>` "
            "(scope and `!` optional, one space after the colon)"
        ]
    errors: list[str] = []
    kind, scope, subject = match["type"], match["scope"], match["subject"]
    if kind not in TYPES:
        errors.append(f"unknown type {kind!r}; use one of: {', '.join(TYPES)}")
    if scope is not None and scope not in valid_scopes:
        errors.append(
            f"unknown scope {scope!r}; use one area from .github/labels.yml "
            f"({', '.join(valid_scopes)}) or no scope for cross-cutting changes"
        )
    if not subject.strip():
        errors.append("empty summary")
    elif CAPITALISED_WORD_RE.match(subject):
        errors.append("summary should start lowercase (imperative: `add ...`, not `Added ...`)")
    if subject.endswith("."):
        errors.append("summary should not end with a period")
    if len(header) > MAX_HEADER_LENGTH:
        errors.append(f"header is {len(header)} characters; keep it under 72 (hard limit 100)")
    return errors


def check_commit_message(message: str, valid_scopes: Sequence[str]) -> list[str]:
    lines = [line for line in message.splitlines() if not line.startswith("#")]
    header = next((line for line in lines if line.strip()), "")
    if GIT_GENERATED_RE.match(header):
        return []
    errors = check_header(header, valid_scopes)
    body_start = lines.index(header) + 1
    if len(lines) > body_start and lines[body_start].strip():
        errors.append("leave a blank line between the header and the body")
    return errors


def main(argv: list[str]) -> int:
    if len(argv) != 2 or argv[0] not in ("check-commit", "check-title"):
        print(__doc__, file=sys.stderr)
        return 2
    command, arg = argv
    scopes = commit_scopes()
    if command == "check-commit":
        errors = check_commit_message(Path(arg).read_text(encoding="utf-8"), scopes)
        what = "commit message"
    else:
        errors = check_header(arg.strip(), scopes)
        what = "PR title"
    for error in errors:
        print(f"{what}: {error}", file=sys.stderr)
    if errors:
        print("See CONTRIBUTING.md -> Commits.", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
