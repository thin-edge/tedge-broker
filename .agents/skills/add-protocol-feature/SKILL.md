---
name: add-protocol-feature
description: Add or complete a feature of NATS, JetStream, MQTT or leaf nodes. Use when an entry of COMPATIBILITY.md is partial or not supported and should be supported, or when an issue asks for a feature that nats-server or mosquitto has.
---

# Add a protocol feature

1. **Is it wanted?** Look into COMPATIBILITY.md and AGENTS.md for what is out of scope. It has
   to be worth its size: a device downloads and stores the program. If in doubt, ask in the
   issue before writing code.
2. **Find out how the reference behaves**, from its documentation, the specification (MQTT) or
   the source (nats-server only, never mosquitto). Note the edge cases: errors and their
   codes, limits, what happens with a restart, with permissions, and with the other protocol.
3. **Write the conformance tests**, in the file of the tier, or as a new tier (see
   `tests/conformance/README.md`). Run them against the reference until they pass there. They
   then say what the broker has to do.
4. **Implement it.** Check each of these:
   - Untrusted input: lengths and counts have a limit before anything is allocated. A new
     parser gets a fuzz target.
   - Permissions and accounts apply.
   - What it queues counts for `src/limits.rs`.
   - It costs nothing on the path of every message unless it is used.
   - NATS, MQTT 3.1.1 and MQTT 5 clients see something sensible.
   - What it stores follows `change-storage`.
5. **A new setting** has the name nats-server or mosquitto uses. Add it to
   `docs/configuration.md`, and as a public field: settings types are `#[non_exhaustive]`, so
   thin-edge.io goes on compiling.
6. Update COMPATIBILITY.md in the same change.
7. Run `just check`, `just conformance`, the reference, `just size`, and `check-performance`
   if it touches the path of messages.

Done when the tests pass against the reference and the broker, and the documents say so.
