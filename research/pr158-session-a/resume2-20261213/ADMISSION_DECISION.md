# Admission source summary: HOLD

Decision at 2026-12-13 07:20 UTC. Candidate `15d4c566`, controller `ca35a1e1`,
default producer `49078800276`, measurement `49080185347`. PR stays `e7113e8e`.

The default product is O3/ThinLTO/CGU1/debug1, Rust 1.100.0. The upstream ZIP
digest, all four independently streamed ELF digests, source trees and actual
rustc commands agree. Native ELF is exactly the retained parent ELF, so no new
Native timing was run. Its previous variable-write/main failure is unchanged.

All 228 TCP and 144 command-interface windows completed their work/state checks,
with zero recorded steal ticks. Both reporters reproduce their three outputs
byte-for-byte. Four separate resource/Lua/lifecycle processes passed; cold and
warm thread count stays four. This is not a peak-memory or startup-latency test.

The production adoption case is insufficient:

- TCP ordinary GET/SET/MGET/mix QPS: +2.33/+1.71/+0.64/-1.48%; CPU/op:
  +3.80/-2.28/-0.60/+0.33%. GET CPU is adverse in five of six rounds.
- After PAUSE/UNPAUSE/EVAL, GET QPS -2.93% (five adverse rounds). With WRITE
  paused, permitted GET QPS -1.30%, CPU +0.92%, P99 +2.52% (six adverse tails).
- 4 KiB/P64 QPS -2.51%, P99 +7.23% (all six tails adverse). Its same-ELF P99
  offset is +5.93%, so this cell does not establish a clean environment gate.
  Keep both facts; do not discard windows or re-run this leaf to rescue it.
- Command MGET QPS +4.67%, CPU -4.19% in six rounds; the other command cells
  are mostly near +/-1%. This isolated improvement cannot outweigh the full
  TCP/control history result or be added to another leaf's gains.
- TCP total PSS deltas are mixed (-134 to +294 KiB), mostly file residency;
  anonymous deltas are small (-4 to +24 KiB). No memory improvement is claimed.

On this host parent/main ordinary GET/SET/MGET/mix QPS is
-49.12/-51.65/-33.39/-46.61%. The candidate does not resolve that regression.
These are this panel's results, not pooled with earlier Actions or H hosts.

The source-reservation model and semantic tests remain useful evidence, but
correctness alone does not justify additional control RMWs and lifecycle
accounting. Keep the patch in research; restore original PR admission before
evaluating H's independent value-view leaf. No integration into #158.

`admission-evidence/` retains the exact small upstream report ZIPs, compressed
build manifest, receipts and readable tables. `verify_admission.py` replays all
372 windows without executing workloads. The 391 MB default-product ZIP stays
in Actions artifact `16662160901`; it is not copied into the repository.
