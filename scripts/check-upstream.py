#!/usr/bin/env python3
"""Checks that docs/upstream.md has a decision for every entry of a nats-server release.

    scripts/check-upstream.py v2.15.4            # needs the network
    scripts/check-upstream.py v2.15.4 --list     # the entries with their numbers

An entry is a point at the top level of the release notes; those below it belong to it. They
are numbered in the order of the notes, beginning with 1, as a pull request may have several
entries and some entries name none.
"""

import re
import subprocess
import sys
from collections import Counter

DOC = "docs/upstream.md"
DECISIONS = ["applies", "covered", "not affected", "open", "out of scope"]


def notes(tag):
    command = ["gh", "release", "view", tag, "-R", "nats-io/nats-server", "--json", "body", "--jq", ".body"]
    text = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    # Without the links to all changes at the end
    text = re.split(r"^#+ Complete Changes", text, flags=re.M)[0]
    return [line[2:].strip() for line in text.splitlines() if re.match(r"[-*] ", line)]


def section(tag):
    with open(DOC, encoding="utf-8") as file:
        text = file.read()
    found = re.search(rf"^## {re.escape(tag.lstrip('v'))}$(.*?)(?=^## |\Z)", text, re.M | re.S)
    if not found:
        sys.exit(f"{DOC} has no section '## {tag.lstrip('v')}'")
    return found.group(1)


def decisions(text):
    """Number of the entry, decision, and the pull requests named with it"""
    for line in text.splitlines():
        cells = [cell.strip() for cell in line.strip("|").split("|")]
        if line.startswith("|") and cells[0].isdigit():
            yield int(cells[0]), cells[2] if len(cells) > 2 else "", set(re.findall(r"#(\d+)", cells[1]))
        elif line.startswith("- "):
            for number, pulls in re.findall(r"\b(\d+)(?: \(([^)]*)\))?(?=,|$)", line.split(":", 1)[-1]):
                yield int(number), "out of scope", set(re.findall(r"#(\d+)", pulls))


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    entries = notes(sys.argv[1])
    if "--list" in sys.argv:
        for number, entry in enumerate(entries, 1):
            print(f"{number:3}  {entry}")
        return 0

    text, problems, seen = section(sys.argv[1]), [], Counter()
    counts = Counter()
    for number, decision, pulls in decisions(text):
        seen[number] += 1
        counts[decision] += 1
        if decision not in DECISIONS:
            problems.append(f"entry {number} has the decision '{decision}', not one of {', '.join(DECISIONS)}")
        if not 1 <= number <= len(entries):
            problems.append(f"there is no entry {number}, the last one is {len(entries)}")
        elif not pulls <= (named := set(re.findall(r"#(\d+)", entries[number - 1]))):
            problems.append(f"entry {number} is about {named or 'no pull request'}, not {pulls}: {entries[number - 1][:80]}")
    for number, entry in enumerate(entries, 1):
        if seen[number] != 1:
            problems.append(f"entry {number} has {seen[number]} decisions instead of one: {entry[:80]}")
    said = dict((name, int(n)) for n, name in re.findall(rf"\b(\d+) ({'|'.join(DECISIONS)})\b", text.split("|", 1)[0]))
    for decision in DECISIONS:
        if said.get(decision, 0) != counts[decision]:
            problems.append(f"the summary says {said.get(decision, 0)} {decision}, there are {counts[decision]}")

    print(f"{len(entries)} entries: " + ", ".join(f"{counts[d]} {d}" for d in DECISIONS))
    for problem in problems:
        print(f"- {problem}", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
