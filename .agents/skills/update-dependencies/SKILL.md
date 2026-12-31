---
name: update-dependencies
description: Update dependencies, or react to a security advisory. Use when the alignment workflow is red because thin-edge.io moved, when cargo-deny reports an advisory, or for pull requests of Dependabot.
---

# Update dependencies

The versions follow thin-edge.io, which embeds the broker: a second version of a crate makes
its program larger.

1. **What differs?** `just alignment` lists it. `just dependencies` shows advisories.
2. **If thin-edge.io moved**, take its versions: change `Cargo.toml` where the requirement
   differs, and `cargo update -p <crate> --precise <version>` for the rest. If it has a new Rust
   version, change `rust-version` in Cargo.toml and `rust-toolchain.toml` together, then fix
   what clippy finds.
3. **For an advisory**, find out first whether we call the code it is about, and say so in the
   pull request. If the fixed version is newer than that of thin-edge.io, take it anyway,
   with an entry in `scripts/alignment.toml` that names the advisory, and tell the
   maintainers that thin-edge.io needs it too. If there is no fix yet, an entry in
   `deny.toml` needs the reason and what would make it urgent.
4. **Read what changed** in the new versions of the crates that handle untrusted input or
   storage: rustls, ring, x509-parser, httparse, tokio, bcrypt.
5. **A new crate** is the last resort: AGENTS.md, rule 8. Prefer one that thin-edge.io has.
6. For the Go modules of the tests: `go get` and `go mod tidy` in `tests/conformance` and
   `tests/bench`. New client versions can show new behavior: `fix-conformance`.
7. Run `just check`, `just conformance`, `just alignment`, `just dependencies` and `just size`.

Done when all pass. The pull request has the size before and after.
