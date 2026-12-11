# PR #158 — new Native causal evidence, 2026-12-11

This evidence commit does not adopt its source candidates or declare completion.
The PR production source remains identical to bc757d4a; the intervening 915a12e
commit retained recovery evidence only. Latest checked main is 6b95449d.

The unchanged builder, driver and runner executed 13 pinned source roles × seven
workloads × three randomized blocks, seed 158, 1.5 s and at least 1000 batches.
All 273 actual runs passed response/final-state checks, sample and duration gates;
the minimum was 1236 batches and 1.500000202 seconds. Native ran on CPUs 0–3;
the client mask 8 was not used by this Native-only panel. No benchmark overlapped
compilation, source work or archiving. All original rows and metadata are retained.
metadata.json embeds each actual build manifest; the separate build index binds
the binaries, source heads/trees and build-contract verification.

The original CI profile was O3, ThinLTO, debug=1, core/driver CGU=1 with Rust 1.100.
Native features were default, fixed-clock and persistence. This does not measure
the server's search/json/key-watch feature union, TCP or durability modes.
P99 is whole-batch closed-loop latency. CPU is process CPU time per command;
Native RSS/PSS include the driver. Three blocks are descriptive evidence, not a
statistical significance claim. All adverse values are retained in the full ledger.

The final overwrite arm still regresses against main: short queue throughput
-14.10%, P99 +8.13%, CPU/command +17.28%, each direction present in all three
blocks. SET throughput is -2.36% and CPU +2.43%. All endpoint process memory
figures remain above main. Improvements against the current PR do not resolve
these main-relative regressions. Several adjacent changes also show material
effects on code paths they do not modify; same-source/build-layout controls are
planned rather than silently labelling those effects noise or direct causation.

The separate Dispatch candidate and its unchanged-production parent each ran
all 121 actual service library tests successfully with O0. Their identical
five new oracles check callbacks, storage borrow scope, exact drop scope,
wrong-type/arity/I/O errors, unwind and RESP2/3. The first parent build failed
because an oracle used incompatible array-reference match arms; its original
log is retained, and both test sources were corrected identically. These are
correctness gates, not release CI or performance acceptance.

Effects and command-identity patches are retained as unaccepted source
candidates. Their inclusion here is not a claim that a benchmark or correctness
gate has passed. Candidate patches include their original local commit sequence.

The user has additionally required real capability modularity in this same PR:
Lua, JSON, Search, Vector, TimeSeries, Probabilistic, Replication, Cluster and
Sentinel. Research must cover compile-time selection, runtime activation, lazy
resources and module-internal efficiency, prioritizing isolation in a complete
feature build. Disabling capabilities alone cannot establish the required gain.
Global TCP/embedded correctness, durability and performance review remains open.
No new PR and no merge.
