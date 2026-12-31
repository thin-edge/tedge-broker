---
name: check-performance
description: Measure throughput, latency, memory and flash writes before and after a change, on this machine and as a small device. Use for changes on the path of messages, of queues or of buffers, and when somebody reports that the broker is slow or uses much memory.
---

# Measure a change

Numbers of different machines, or of different runs hours apart, cannot be compared.

1. **Build both versions** as they are released: `scripts/build-release.sh <target>` for
   Linux, or `cargo build --release` here. Keep the program from before the change.
2. **Compare them in turns**, on an idle machine: before, after, before, after. Use
   `tests/bench/run.sh` with `-runs 5`, see `tests/bench/README.md`. A difference counts only
   if it is larger than the difference between two runs of the same version.
3. **Look at all of these**, not only at the one you improved:

   | What | Limit |
   |---|---|
   | MQTT QoS 0 and QoS 1, also with a persistent session | at least 100,000 messages per second on a PC |
   | Idle memory, memory for each client | not worse |
   | `just small-device`, and with 21 MiB: `MEMORY=42 tests/bench/vdevice.sh <armv7 program>` | passes |
   | Flash writes (`evidence` workflow) | next to nothing for messages that are passed on |
   | `just size` | within the limit |

4. **Profile before you optimize.** Say what the profile showed.
5. A gain that needs `unsafe`, more memory on small devices, or later acknowledgements is
   not a gain here.

Done when the pull request has a table with both versions, the machine and the number of runs.
