#!/usr/bin/env python3
"""Checks that the broker fits into thin-edge.io, which embeds it.

    scripts/check-alignment.py [--ref main] [--dir <checkout of thin-edge.io>]

- The Rust version is the same.
- Crates that both use have a version that thin-edge.io has in its Cargo.lock, and the
  same requirement in Cargo.toml, so that embedding the broker adds no second version.
- Crates that thin-edge.io does not have, and other exceptions, are listed with a
  reason in scripts/alignment.toml.
- Every target thin-edge.io is released for is one of the broker's.
"""

import argparse
import re
import subprocess
import sys
import tomllib
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RAW = "https://raw.githubusercontent.com/thin-edge/thin-edge.io"


def locked(text):
    versions = {}
    for package in tomllib.loads(text)["package"]:
        versions.setdefault(package["name"], set()).add(package["version"])
    return versions


def requirements(tables):
    found = {}
    for table in tables:
        for name, value in table.items():
            found[name] = value if isinstance(value, str) else value.get("version")
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--ref", default="main", help="branch, tag or commit of thin-edge.io")
    parser.add_argument("--dir", type=Path, help="a checkout to compare with, instead of GitHub")
    args = parser.parse_args()

    def theirs(path):
        if args.dir:
            return (args.dir / path).read_text()
        with urllib.request.urlopen(f"{RAW}/{args.ref}/{path}", timeout=60) as answer:
            return answer.read().decode()

    problems = []
    exceptions = tomllib.loads((ROOT / "scripts/alignment.toml").read_text())
    unused = set(exceptions["crates"])
    ours = tomllib.loads((ROOT / "Cargo.toml").read_text())
    workspace = tomllib.loads(theirs("Cargo.toml"))["workspace"]

    rust = workspace["package"]["rust-version"]
    toolchain = tomllib.loads((ROOT / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
    for where, version in [("Cargo.toml", ours["package"]["rust-version"]), ("rust-toolchain.toml", toolchain)]:
        if version != rust:
            problems.append(f"{where} has Rust {version}, thin-edge.io {rust}")

    our_lock = locked((ROOT / "Cargo.lock").read_text())
    their_lock = locked(theirs("Cargo.lock"))
    del our_lock[ours["package"]["name"]]
    shared = 0
    for name, versions in sorted(our_lock.items()):
        expected = their_lock.get(name)
        if expected and versions <= expected:
            shared += 1
        elif name in exceptions["crates"]:
            unused.discard(name)
        elif expected:
            problems.append(f"{name} {', '.join(versions)}: thin-edge.io has {', '.join(sorted(expected))}")
        else:
            problems.append(f"{name} is new to thin-edge.io: use one of its crates, or give a reason in alignment.toml")
    for name in sorted(unused):
        problems.append(f"alignment.toml lists {name}, which needs no exception")

    platforms = ours.get("target", {}).values()
    tables = [t.get(kind, {}) for t in [ours, *platforms] for kind in ("dependencies", "dev-dependencies")]
    required = requirements([workspace["dependencies"]])
    for name, version in sorted(requirements(tables).items()):
        if required.get(name) not in (None, version) and name not in exceptions["crates"]:
            problems.append(f"Cargo.toml asks for {name} {version}, thin-edge.io for {required[name]}")

    released = set(re.findall(r"^\s*- target: (\S+)$", theirs(".github/workflows/build-workflow.yml"), re.M))
    build = [ROOT / "scripts/build-release.sh", "--list"]
    targets = set(subprocess.run(build, check=True, capture_output=True, text=True).stdout.split())
    if not released:
        problems.append("Found no targets in the build-workflow.yml of thin-edge.io: adapt this script")
    for target in sorted(released - targets):
        problems.append(f"thin-edge.io is released for {target}, the broker is not")

    print(f"Rust {rust}; {shared} of {len(our_lock)} crates as in thin-edge.io; {len(targets)} targets")
    for problem in problems:
        print(f"- {problem}", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
