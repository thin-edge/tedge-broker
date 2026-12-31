#!/usr/bin/env python3
"""Compares the tests with those of another commit: none may vanish or be skipped quietly.

    scripts/check-guards.py [<base, by default origin/main>]

A test that is gone, renamed or skipped, and a relaxed check for a reference broker, need
an entry in tests/removed.toml. That file, like the limits, has owners who have to approve
it (.github/CODEOWNERS). Moving a test to another file is fine.
"""

import re
import subprocess
import sys
import tomllib
from collections import Counter

# What tells a test, by language; the last group is its name
RUST = re.compile(r"^\s*#\[(?:tokio::)?test\b[^\n]*\]\s*(?:#\[[^\n]*\]\s*|//[^\n]*\n\s*)*(?:async\s+)?fn\s+(\w+)", re.M)
GO = re.compile(r"^func (Test\w+)\(", re.M)
FUZZ = re.compile(r'^\[\[bin\]\]\s*name = "(\w+)"', re.M)
SKIPPED = {
    ".rs": re.compile(r"#\[(?:ignore\b|cfg_attr\([^\n]*\bignore\b)"),
    ".go": re.compile(r"\bt\.Skip\w*\(|\b(?:skipK|k)nownDeviation\w*\("),
}


def git(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True).stdout.decode(errors="replace")


def files(commit):
    """The tests and sources of a commit, or of the working directory"""
    if commit:
        for path in git("ls-tree", "-r", "--name-only", commit, "src", "tests", "fuzz").splitlines():
            if path.endswith((".rs", ".go")) or path == "fuzz/Cargo.toml":
                yield path, git("show", f"{commit}:{path}")
    else:
        for path in git("ls-files", "-co", "--exclude-standard", "src", "tests", "fuzz").splitlines():
            if path.endswith((".rs", ".go")) or path == "fuzz/Cargo.toml":
                try:
                    yield path, open(path, encoding="utf-8").read()
                except FileNotFoundError:
                    pass


def inventory(commit):
    tests, skipped = Counter(), Counter()
    for path, text in files(commit):
        if path.endswith(".rs"):
            tests.update(RUST.findall(text))
        elif path.endswith(".go"):
            tests.update(GO.findall(text))
        else:
            tests.update(f"fuzz target {name}" for name in FUZZ.findall(text))
        for ending, pattern in SKIPPED.items():
            if path.endswith(ending):
                skipped[path] += len(pattern.findall(text))
    return tests, skipped


def main():
    base = git("merge-base", sys.argv[1] if len(sys.argv) > 1 else "origin/main", "HEAD").strip()
    with open("tests/removed.toml", "rb") as file:
        allowed = tomllib.load(file)
    (before, skipped_before), (after, skipped_after) = inventory(base), inventory(None)

    problems = [
        f"The test {name} is gone" for name in sorted(before - after) if name not in allowed["tests"]
    ]
    added = sum(skipped_after.values()) - sum(skipped_before.values())
    if added > 0 and skipped_after != skipped_before:
        for path in sorted(skipped_after):
            more = skipped_after[path] - skipped_before[path]
            if more > 0 and path not in allowed["skipped"]:
                problems.append(f"{path} skips or relaxes {more} more")

    print(f"{sum(after.values())} tests, {sum(before.values())} at {base[:7]}")
    for problem in problems:
        print(f"- {problem}: undo it, or give the reason in tests/removed.toml", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
