---
name: fix-conformance
description: Find out why a conformance test fails and fix the broker or the test. Use when the conformance workflow is red, weekly against the latest releases or on a pull request, or when a client behaves differently with this broker than with nats-server or mosquitto.
---

# From a failing conformance test to a fix

1. **Get the failure**: `gh run view <run> --log-failed`. The artifact `conformance-<broker>`
   has the results, and the configuration and log of the broker. Note the versions of the
   reference and of the client libraries: the weekly run uses the latest ones.
2. **Reproduce it**: `GO_TEST_FLAGS="-run ^TestName$ -v" just conformance`. For the weekly
   run, take the same versions first: `tests/nats-server-version`, and `go get` in
   `tests/conformance`. If it fails only now and then, repeat it with `-count=50`, also under
   load, and find the reason. Never just run it again.
3. **Run it against the reference**: `just reference nats`, or `mosquitto`.

   | Reference | This broker | Meaning |
   |---|---|---|
   | passes | fails | A bug of the broker. Fix the broker, not the test |
   | fails | fails | The behavior of the reference or of the client library changed. Go on with step 4 |
   | fails | passes | The same, or the test depends on time or on the machine |

4. **If the reference changed**, find the change in its release notes. Is it on purpose? Then
   the test and the broker follow, and `docs/upstream.md` gets an entry (`upstream-sync`).
   Is it a bug of the reference? Then use `knownDeviation` with the reason, for the
   reference only. The broker always runs every check.
5. **Fix the cause**, and look for the same mistake elsewhere: the same rule often holds for
   MQTT 3.1.1, MQTT 5, NATS and leaf nodes, which have code of their own.
6. Add a unit test next to the code if the bug can be shown without a client.
7. Run `just check`, `just conformance`, and the reference that the test belongs to.

Done when the test passes against both, and the pull request says what clients noticed.
