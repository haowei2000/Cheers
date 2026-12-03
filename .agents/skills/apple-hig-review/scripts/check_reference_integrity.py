#!/usr/bin/env python3
"""Verify protected Apple HIG reference files against the committed manifest."""

from __future__ import annotations

import hashlib
from pathlib import Path
import sys


SKILL_DIR = Path(__file__).resolve().parent.parent
MANIFEST = SKILL_DIR / ".reference-integrity.sha256"


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def main() -> int:
    failures: list[str] = []
    entries = 0

    for raw_line in MANIFEST.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        expected, relative = line.split(maxsplit=1)
        relative = relative.removeprefix("*")
        path = SKILL_DIR / relative
        entries += 1
        if not path.is_file():
            failures.append(f"missing: {relative}")
            continue
        actual = sha256(path)
        if actual != expected:
            failures.append(
                f"changed: {relative}\n  expected {expected}\n  actual   {actual}"
            )

    if entries == 0:
        failures.append("manifest contains no protected files")

    if failures:
        print("Reference integrity check failed:", file=sys.stderr)
        print("\n".join(failures), file=sys.stderr)
        print(
            "Review the normative diff before deliberately refreshing the manifest.",
            file=sys.stderr,
        )
        return 1

    print(f"Reference integrity OK ({entries} protected files).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
