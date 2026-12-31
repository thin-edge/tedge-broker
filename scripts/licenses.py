#!/usr/bin/env python3
"""Prints the licenses and notices of all code of others in the program for a target.

    scripts/licenses.py <target>

An archive of a release has them as THIRD-PARTY-LICENSES.txt, see scripts/package.py. They
are read from the sources that the program is built from: from the license files, and from
the comments with a copyright, as some crates have licenses only there. These sources are

- the crates of Cargo.lock that are linked for the target,
- the standard library of the Rust version in use,
- what zig adds to the program, of which only the license files are read.

It is an error if there is no license file for one of them, or if deny.toml does not allow
the license of a crate.
"""

import html
import json
import os
import platform
import re
import subprocess
import sys
import tomllib
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEXT = re.compile(r"(^|[-_.])((un)?licen[sc]es?|copying|copyright|notice|third.?party)(?![a-z])", re.I)
# Sources with comments, and what a line of a comment starts with. Assembler is made from .pl
SOURCES = {".rs", ".c", ".h", ".inl", ".S", ".asm", ".pl"}
COMMENT = re.compile(r"\s*(//[/!]?|/\*+|\*+/?|[@;]|#(?!\w))")
COPYRIGHT = re.compile(r"copyright\s*(\(c\)|[©ⓒ]|\d{4}|notice)|(\(c\)|[©ⓒ])\s*\d{4}", re.I)
UNUSED = re.compile(r"tests?$|benches$|examples$|^stdarch-gen", re.I)
LINE = "=" * 78


def output(*command, **env):
    result = subprocess.run(command, cwd=ROOT, env={**os.environ, **env}, stdout=subprocess.PIPE, text=True)
    if result.returncode:
        sys.exit(f"{command[0]} {command[1]} failed")
    return result.stdout


def read(path):
    return path.read_text(encoding="utf-8", errors="replace").strip()


def is_allowed(expression, allowed):
    """Whether an SPDX expression can be met with the allowed licenses alone"""
    # Some old crates have MIT/Apache-2.0, which means OR
    tokens = re.findall(r"[()]|[^\s()]+(?: WITH [^\s()]+)?", expression.replace("/", " OR "))
    terms = {"(": "(", ")": ")", "OR": "or", "AND": "and"}
    # Nothing of the expression itself is evaluated: a license becomes True or False
    return bool(tokens) and eval(" ".join(terms.get(token, str(token in allowed)) for token in tokens))


def packages(target, manifest, **env):
    """All packages that a workspace may use for a target, by name and version"""
    metadata = ["cargo", "metadata", "--locked", "--all-features", "--format-version", "1", "--filter-platform", target]
    found = json.loads(output(*metadata, "--manifest-path", str(manifest), **env))["packages"]
    return {(package["name"], package["version"]): package for package in found}


def broker_crates(target):
    """Without build dependencies and procedural macros: they run in the build only"""
    tree = output(
        *["cargo", "tree", "--locked", "--target", target, "--edges", "normal,no-proc-macro"],
        *["--prefix", "none", "--format", "{p}"],
    )
    names = {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    known = packages(target, ROOT / "Cargo.toml")
    crates = [known[name, version.removeprefix("v")] for name, version in sorted(names)]
    return [crate for crate in crates if crate["source"]]


def standard_library(target):
    """The crates of the standard library from the registry, and the license files of its own"""
    sysroot = Path(output("rustc", "--print", "sysroot").strip())
    source = sysroot / "lib/rustlib/src/rust/library"
    if not source.is_dir():
        output("rustup", "component", "add", "rust-src")
    # As for cargo -Zbuild-std, the sources need features that only the build of Rust may use
    known = packages(target, source / "Cargo.toml", RUSTC_BOOTSTRAP="1")
    built = (sysroot / "lib/rustlib" / target / "lib").glob("*.rlib")
    names = {re.sub(r"^lib(.*)-[0-9a-f]+$", r"\1", path.stem) for path in built}
    if "std" not in names:
        sys.exit(f"Found no standard library for {target}: build the program first")
    crates = [crate for _, crate in sorted(known.items()) if crate["name"].replace("-", "_") in names]
    if missing := names - {crate["name"].replace("-", "_") for crate in crates}:
        sys.exit(f"Found no source of these parts of the standard library: {sorted(missing)}")

    notice = read(sysroot / "share/doc/rust/COPYRIGHT-library.html")
    notice = notice[notice.index("<body") : notice.index('<h2 id="out-of-tree-dependencies"')]
    notice = html.unescape(re.sub(r"<[^>]+>", "", notice))
    texts = [("COPYRIGHT", re.sub(r"\s*\n\s*", "\n", notice).strip())]
    licenses = sysroot / "share/doc/rust/licenses"
    texts += [(path.name, read(path)) for path in [licenses / "Apache-2.0.txt", licenses / "Unicode-3.0.txt"]]
    # Parts with a license file of their own, such as compiler-builtins and stdarch
    own = [path for path in license_files(source) if "vendor" not in path.relative_to(source).parts]
    texts += [(str(path.relative_to(source)), read(path)) for path in own]
    if not any("compiler-builtins" in name for name, _ in texts):
        sys.exit(f"Found no license of compiler-builtins in {source}")
    texts += [(str(path.relative_to(source)), text) for path, text in source_notices(source)]
    return [crate for crate in crates if crate["source"]], texts


def linker_parts(target):
    """What is linked in besides Rust, by its name: the C library, and the runtime of zig"""
    if "-apple-" in target and platform.system() == "Darwin":
        return {}  # Built without zig
    if not (found := re.search(r'lib_dir"?\s*[=:]\s*"([^"]+)"', output("zig", "env"))):
        sys.exit("Found no lib_dir in the output of zig env")
    library = Path(found.group(1))
    # The archive of zig has it next to lib, and Homebrew one level above
    beside = [parent / "LICENSE" for parent in library.parents[:2]]
    parts = {"compiler_rt of zig (MIT)": next(filter(Path.is_file, beside), beside[0])}
    if "-linux-" in target:
        parts["libunwind of LLVM (Apache-2.0 WITH LLVM-exception)"] = library / "libunwind/LICENSE.TXT"
    if "-musl" in target:
        # The musl that is linked is that of Rust, which comes without its license
        parts["musl (MIT)"] = library / "libc/musl/COPYRIGHT"
    elif "-gnu" in target:
        # Only these: the library itself is that of the system
        start = "start files of glibc (LGPL-2.1-or-later, with the permission to link them into any program)"
        parts[start] = library / "libc/glibc/LICENSES"
    return {name: read(path) for name, path in parts.items()}


def license_files(directory):
    paths = (path for path in directory.rglob("*") if path.is_file() and path.suffix not in SOURCES)
    return sorted(path for path in paths if TEXT.search(path.name) or path.parent.name == "LICENSES")


def source_notices(directory):
    """The comments with a copyright: ring and others have licenses only there"""
    for path in sorted(directory.rglob("*")):
        folders = path.relative_to(directory).parts[:-1]
        if path.suffix not in SOURCES or any(UNUSED.search(folder) or folder == "vendor" for folder in folders):
            continue
        comment, open_comment = [], False
        for line in [*read(path).splitlines(), ""]:
            if open_comment or COMMENT.match(line):
                open_comment = "*/" not in line and (open_comment or line.lstrip().startswith("/*"))
                comment.append(COMMENT.sub("", line, count=1).replace("*/", "").rstrip())
                continue
            text = "\n".join(comment).strip("\n")
            if COPYRIGHT.search(text):
                yield path, text
            comment = []


def title(target):
    return f"Code of others in tedge-broker for {target}\n"


def report(target):
    """All of it as one text"""
    allowed = set(tomllib.loads((ROOT / "deny.toml").read_text())["licenses"]["allow"])
    ours = broker_crates(target)
    theirs, rust_texts = standard_library(target)
    problems = []
    # Many crates have the same text: it is printed once, for all of them
    texts, users = {}, defaultdict(list)

    def add(user, text):
        key = " ".join(text.split())
        texts.setdefault(key, text)
        users[key].append(user)

    def add_crates(crates):
        lines = []
        for crate in crates:
            name = f"{crate['name']} {crate['version']}"
            directory = Path(crate["manifest_path"]).parent
            files = [(path, read(path)) for path in license_files(directory)]
            if not any(text for _, text in files):
                problems.append(f"{name} has no license text")
            if not is_allowed(crate["license"] or "", allowed):
                problems.append(f"{name} has the license {crate['license']}, which deny.toml does not allow")
            for path, text in [*files, *source_notices(directory)]:
                add(f"{name}: {path.relative_to(directory)}", text)
            lines.append(f"  {name} ({crate['license']}) {crate['repository'] or ''}".rstrip())
        return lines

    listed = ["Rust crates:", *add_crates(ours), "", "Crates in the Rust standard library:", *add_crates(theirs)]
    rust = output("rustc", "--version").strip()
    listed += ["", "Other parts:", f"  Rust standard library of {rust} (MIT OR Apache-2.0, and others below)"]
    for name, text in rust_texts:
        add(f"Rust standard library: {name}", text)
    for name, text in linker_parts(target).items():
        listed.append(f"  {name}")
        add(name, text)

    if problems:
        sys.exit("\n".join(f"- {problem}" for problem in problems))
    head = [
        title(target),
        "tedge-broker has the Apache License 2.0, see LICENSE.txt. The program also contains the",
        "code listed here. Their licenses and notices follow, each once, with those that have it.",
        "Some are from the comments of source files, also of files that are not used on this target.",
    ]
    blocks = ["\n".join([LINE, *users[key], LINE, "", text, ""]) for key, text in texts.items()]
    return "\n".join([*head, "", *listed, "", *blocks])


if __name__ == "__main__":
    if len(sys.argv) != 2 or sys.argv[1].startswith("-"):
        sys.exit(__doc__.strip())
    print(report(sys.argv[1]))
