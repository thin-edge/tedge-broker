---
name: prepare-release
description: Prepare a release: version, change log and evidence, as a pull request. Stops before anything is published. Use when a maintainer asks for a release.
---

# Prepare a release

**You prepare, a maintainer publishes.** Create no tag, no release, not even a draft, and no
crate. `release.yml` builds the files and makes a draft of the release: you may start it as a
dry run only, without `draft`.

1. **Is `main` ready?** `ci`, `targets`, `conformance`, `evidence`, `fuzz` and `alignment` are
   green for its latest commit. `docs/upstream.md` has no release of nats-server that is
   older than two weeks and not gone through. No open issue has the label `blocker`.
2. **Version**, by [semantic versioning](https://semver.org): before 1.0, a change that breaks
   thin-edge.io, the configuration or the storage raises the second number.
   Compare the public interface with the last tag, for example with `cargo semver-checks`.
3. **CHANGELOG.md**: what an operator, and a program that embeds the broker, notice. The pull
   requests since the last release say it under "What changes, and why". Group it
   into added, changed, fixed and security. Write what happened to users, not what changed
   in the code. Breaking changes come first, with what to do. The heading is the version with
   the date, such as `## 0.2.0 (2027-01-31)`, and this part is the text of the release:
   `scripts/release-notes.py` shows it. Known problems have a part of their own, stated
   plainly: go through those of the last release and through the open issues, and check for
   each whether it is still there.
4. **Long evidence**: start `evidence` with `-f soak=320m`, and `fuzz` with `-f seconds=3600`.
5. **thin-edge.io**: say which of its tests ran with this version, and which did not.
6. **Update** the version in Cargo.toml and Cargo.lock, the `version=` under "Try it" in
   README.md, and what SECURITY.md says about the versions that get fixes. Run `just check`
   and `cargo publish --dry-run`.
7. **Dry run**: `gh workflow run release.yml --ref <branch>` builds, packs and runs every
   target, on macOS too. Its summary has the text of the release, and the artifact
   `tedge-broker-release` the files. Unpack the one for your machine, and go through "Try it"
   in README.md with it.
8. **Open the pull request**, with links to all runs, the known problems, and what was not
   tested. Say who has to approve it, and what they do after the merge:
   - start [release.yml](https://github.com/thin-edge/tedge-broker/actions/workflows/release.yml)
     from `main`, with `draft` ticked,
   - read the draft on the page of the releases, and press "Publish release". This makes the
     tag `v<version>` on the commit that was built, and only then the links in the text work. A draft that is not wanted is deleted
     there, and leaves nothing behind.

Done when a maintainer has everything for a decision. Stop there.
