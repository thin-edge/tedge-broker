---
name: prepare-release
description: Prepare a release: version, change log and evidence, as a pull request. Stops before anything is published. Use when a maintainer asks for a release.
---

# Prepare a release

**You prepare, a maintainer publishes.** Create no tag, no release and no crate.

1. **Is `main` ready?** `ci`, `targets`, `conformance`, `evidence`, `fuzz` and `alignment` are
   green for its latest commit. `docs/upstream.md` has no release of nats-server that is
   older than two weeks and not gone through. No open issue has the label `blocker`.
2. **Version**, by [semantic versioning](https://semver.org): before 1.0, a change that breaks
   thin-edge.io, the configuration or the storage raises the second number.
   Compare the public interface with the last tag, for example with `cargo semver-checks`.
3. **CHANGELOG.md**: what an operator, and a program that embeds the broker, notice. The pull
   requests since the last release say it under "What changes, and why". Group it
   into added, changed, fixed and security. Write what happened to users, not what changed
   in the code. Breaking changes come first, with what to do.
4. **Long evidence**: start `evidence` with `-f soak=320m`, and `fuzz` with `-f seconds=3600`.
5. **thin-edge.io**: say which of its tests ran with this version, and which did not.
6. **Update** the version in Cargo.toml and Cargo.lock, and run `just check` and
   `cargo publish --dry-run`.
7. **Open the pull request**, with links to all runs, the known problems, and what was not
   tested. Say who has to approve it.

Done when a maintainer has everything for a decision. Stop there.
