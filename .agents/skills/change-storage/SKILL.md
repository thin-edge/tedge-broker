---
name: change-storage
description: Extra steps for any change of what the broker writes to disk or to its RAM directory, or of when it acknowledges, syncs or deletes. Use for changes in src/store, src/mqtt/journal.rs, retained.rs, snapshot.rs, message_log.rs, src/state_dir.rs, src/files.rs, src/runtime_dir.rs, and in src/jetstream/stream.rs, consumer.rs and mod.rs of what is saved, confirmed or deleted.
---

# Change the storage

Mistakes here lose messages, and show months later. The bar is higher than elsewhere.

**Is it a small change?** It is if it changes no format and no order of writes, syncs, deletes
and acknowledgements, and only makes reading or counting safer. Then steps 1 to 5 are one
sentence each in the pull request, and of step 6 only `STORE_TEST_SEEDS` is needed. If in
doubt, it is not small.

1. **Write down what may be on the disk** after a crash at each step of the new sequence of
   writes, renames, deletes and syncs, in the pull request. A rename or a new file is
   only safe once its directory is synced. For each state, say what the next start does.
2. **Keep reading what earlier versions wrote.** Add a test with files written by the version
   before the change (made with `examples/store_tool.rs`, checked in, small), not with files
   made by the new code. If neither the format nor what is accepted changes, say so instead.
   If an earlier version could misread the new files, raise `FORMAT` in `src/state_dir.rs`;
   its comment says what happens to a device that is downgraded.
3. **Order**: store, then sync if `always`, then acknowledge. Delete the old copy only once the
   new one is as safe as the old one was.
4. **Failures of the disk**: full, read-only, a write cut short, a damaged record. Each has
   tests in `src/store/tests.rs` and `src/mqtt/session_tests.rs` that show how to
   simulate it. Nothing is acknowledged, and the broker goes on.
5. **Flash**: count what is written now for each message, before and after.
6. **Run**, besides `just check` and `just conformance`:
   - `STORE_TEST_SEEDS=0..200 just test store`, random operations with crashes in between
   - `just fuzz store_recovery 600` and `just fuzz jetstream_api 600`
   - the `evidence` workflow for the branch: power cuts, full disk, flash wear and soak. The
     control of the power cut job must lose messages, or the job proves nothing
7. Ask for a review with `review-change` that is told to look for a state in step 1 that
   is missing. If you rewrite the fix after it, ask for another one.

Done when all of it passes and the pull request has the list of step 1. Merge it only then: the
required checks include neither `evidence` nor the review.
