#!/usr/bin/env python3
"""Prints the text of a release: the part of CHANGELOG.md for the version in Cargo.toml.

    scripts/release-notes.py [--unreleased]

The heading of that part is the version, such as "## 0.2.0" or "## 0.2.0 (2027-01-31)". With
--unreleased it takes "## Unreleased" if there is none for the version yet. It is an error
if the part is empty. In a GitHub workflow, it sets the outputs version and prerelease too.
"""

import os
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPOSITORY = "https://github.com/thin-edge/tedge-broker"


def section(changelog, heading):
    found = re.search(rf"^## {re.escape(heading)}(?: \(.*\))?\n(.*?)(?=^## |\Z)", changelog, re.M | re.S)
    return found.group(1).strip() if found else ""


def main():
    if sys.argv[1:] not in ([], ["--unreleased"]):
        print(__doc__.strip(), file=sys.stderr)
        return 2
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    changelog = (ROOT / "CHANGELOG.md").read_text()
    changes = section(changelog, version)
    if not changes and sys.argv[1:]:
        print(f"No '## {version}' in CHANGELOG.md yet: this is '## Unreleased'", file=sys.stderr)
        changes = section(changelog, "Unreleased")
    if not changes:
        print(f"CHANGELOG.md has nothing under '## {version}'", file=sys.stderr)
        return 1
    # Before 1.0, and for versions such as 1.1.0-rc.1
    preview = version.startswith("0.") or "-" in version
    if preview:
        print("**This is a preview to try out, not for production.**\n")
    tree = f"{REPOSITORY}/blob/v{version}"
    print(
        f"[Try it]({tree}/README.md#try-it) says which file is for your device and how to start.\n"
        f"[COMPATIBILITY.md]({tree}/COMPATIBILITY.md) lists what is supported.\n"
    )
    print(changes)
    if "GITHUB_OUTPUT" in os.environ:
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as outputs:
            outputs.write(f"version={version}\nprerelease={str(preview).lower()}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
