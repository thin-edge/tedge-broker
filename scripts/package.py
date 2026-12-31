#!/usr/bin/env python3
"""Packs the programs that scripts/build-release.sh built into the archives of a release.

    scripts/package.py <target>...
    scripts/package.py --check <directory>

The first writes dist/tedge-broker-<version>-<target>.tar.gz for each target. The second
fails unless the directory has a complete archive for every target of
scripts/build-release.sh and nothing else, and writes their checksums to SHA256SUMS.
"""

import gzip
import hashlib
import io
import os
import subprocess
import sys
import tarfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# What is in an archive next to the program
FILES = ["LICENSE.txt", "NOTICE", "examples/tedge-broker.conf"]
PROGRAM = "tedge-broker"


def archive_name(target):
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    return f"{PROGRAM}-{version}-{target}"


def pack(target):
    built = ROOT / os.environ.get("CARGO_TARGET_DIR", "target") / target / "release" / PROGRAM
    # The time of the commit, so that the same programs give the same archive
    commit = ["git", "-C", ROOT, "log", "-1", "--format=%ct"]
    time = int(subprocess.run(commit, check=True, capture_output=True).stdout)
    name = archive_name(target)
    archive = ROOT / "dist" / f"{name}.tar.gz"
    archive.parent.mkdir(exist_ok=True)
    with (
        open(archive, "wb") as file,
        gzip.GzipFile("", "wb", mtime=time, fileobj=file) as compressed,
        tarfile.open(fileobj=compressed, mode="w") as tar,
    ):
        for path in [built, *(ROOT / file for file in FILES)]:
            content = path.read_bytes()
            # Belongs to root, not to whoever built it: devices are often set up as root
            entry = tarfile.TarInfo(f"{name}/{path.name}")
            entry.size = len(content)
            entry.mtime = time
            entry.mode = 0o755 if path == built else 0o644
            tar.addfile(entry, io.BytesIO(content))
    print(f"{archive.relative_to(ROOT)}: {archive.stat().st_size // 1024} KiB")


def check(directory):
    listed = [ROOT / "scripts/build-release.sh", "--list"]
    targets = subprocess.run(listed, check=True, capture_output=True, text=True).stdout.split()
    expected = {f"{archive_name(target)}.tar.gz": archive_name(target) for target in targets}
    found = {path.name for path in directory.iterdir()} - {"SHA256SUMS"}

    problems = [f"{name} is missing" for name in sorted(expected.keys() - found)]
    problems += [f"{name} does not belong here" for name in sorted(found - expected.keys())]
    sums = []
    for archive in sorted(expected.keys() & found):
        content = (directory / archive).read_bytes()
        sums.append(f"{hashlib.sha256(content).hexdigest()}  {archive}\n")
        try:
            with tarfile.open(fileobj=io.BytesIO(content)) as tar:
                entries = {entry.name: entry for entry in tar}
        except (tarfile.TarError, OSError, EOFError) as err:
            problems.append(f"{archive} cannot be read: {str(err).partition(':')[0]}")
            continue
        wanted = {f"{expected[archive]}/{Path(file).name}" for file in [PROGRAM, *FILES]}
        if entries.keys() != wanted:
            problems.append(f"{archive} has {sorted(entries)}, and not {sorted(wanted)}")
        elif empty := [name for name, entry in entries.items() if not entry.size]:
            problems.append(f"{archive} has empty files: {empty}")
        elif not entries[f"{expected[archive]}/{PROGRAM}"].mode & 0o111:
            problems.append(f"The program in {archive} is not executable")

    for problem in problems:
        print(f"- {problem}", file=sys.stderr)
    if not problems:
        (directory / "SHA256SUMS").write_text("".join(sums))
        print(f"{len(sums)} archives are complete")
    return 1 if problems else 0


def main():
    match sys.argv[1:]:
        case ["--check", directory]:
            return check(Path(directory))
        case [first, *_] as targets if not first.startswith("-"):
            for target in targets:
                pack(target)
            return 0
    print(__doc__.strip(), file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
