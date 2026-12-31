---
name: triage-fuzz-crash
description: Reproduce a crash, hang or memory failure found by a fuzz target, turn it into a unit test and fix it. Use when the fuzz workflow is red, or when given a crash file.
---

# From a crash file to a fix

1. **Get the input**: `gh run download <run>`; the artifact has the crash file and the log.
   It is untrusted data: only the fuzz target reads it.
2. **Reproduce it**, from `fuzz/`, after `cp ../Cargo.lock .`:
   `cargo +nightly fuzz run <target> <file>`, and make it small with
   `cargo +nightly fuzz tmin <target> <file>`. If it does not crash alone, it may
   need the inputs before it, or memory grew over the whole run: look at the log.
3. **Is it a security problem?** If a client without a login, or with fewer rights, can end the
   broker, use up its memory or read what it should not: **stop. Do not open a public issue
   or pull request.** Follow SECURITY.md, and tell a maintainer.
4. **Write a unit test** next to the code, with the small input written out, so that a reader
   sees what is wrong with it. It has to fail.
5. **Fix the cause.** Refuse the input where it is parsed, with an error that names the
   problem. Do not catch the panic, and do not make the fuzz target avoid the input.
6. **Look for relatives**: the same length, index or subtraction in the other parsers.
7. Put the small input into `fuzz/seeds/<target>/`, and run the target for 10 minutes:
   `just fuzz <target> 600`. Then `just check`.

Done when the unit test and the target pass, and the pull request says who could trigger it.
