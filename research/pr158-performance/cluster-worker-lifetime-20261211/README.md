# PR #158 — Cluster worker reservations, 2026-12-11

This change repairs Cluster bus reservations that survived a failed thread
launch or an unwinding worker. An incoming connection slot and an outgoing
target now have small owning guards. Dropping the rejected launch closure or
unwinding the running closure releases the reservation; normal completion uses
the same cleanup. The incoming limit remains 128 and duplicate outgoing targets
remain suppressed. Poisoned outgoing cleanup recovers the owned set for removal.

The bus launch helpers are shared with six regression tests. A test-only hook
deterministically returns an error before the OS launcher; this tests the real
closure cleanup path, not actual OS thread exhaustion. The unwind tests launch
real threads and observe their panic through `join`. The helper extraction is
part of this source delta and has not received release performance acceptance.

## Exact source and publication scope

The test base is `fca666f89ec3671be342f79932b3b25ea075fd1c`. Its common-test parent
is `34bb6b6d9ca36e3634faf9ee52f8b7b9e807dfcd`, and the corrected candidate is
`d7131e27f698301d635671322f0f05346e326970`. The publication parent for this packet
is `33d0c85fd374fc04243e6b7ee75e89748a1f9c21`. The two bus files in the staged
result are byte-for-byte the tested candidate files. The publication parent's
original bus file is byte-for-byte the test base's bus file.

Only `crates/nazo-state-server/src/cluster/bus.rs` and its new
`bus/launch_tests.rs` change in production/test source. All other inherited Git
blobs, including the Probabilistic capability, TimeSeries, Vector, Sentinel,
metadata-unwind fix, CI configuration and existing research evidence, are
preserved. The source manifest updates only these changed/new files and this
evidence directory, with its existing self-exclusion rule.

The latest publication tree was not rebuilt by these recorded gates. The
results below belong to the exact fca-derived pair; preserving the two tested
files on the later parent does not turn them into a complete latest-tree gate.

## Recorded O0 correctness results

| Source / gate | Actual outcome |
| --- | --- |
| Common-test parent, six focused lifetime cases | 2 passed, 4 expected semantic failures, 116 filtered; exit 101; `accepted=false` |
| Corrected candidate, complete server library | 122 passed, 0 failed, 0 ignored, 0 filtered |
| Corrected candidate, complete TCP integration target | 61 passed, 0 failed, 0 ignored, 0 filtered |
| Focused rerun on the same candidate library ELF | 6 passed, 116 filtered; these are already included in the 122 library tests |
| Normal Cluster harness, Native Sync | Three-node CLI create/check, routing, publication, restart and four-node replication/failover/client checks passed |

The four parent failures are incoming/outgoing launch failure and
incoming/outgoing worker unwind. The two passing controls exercise the 128-slot
limit and same-target suppression with an independent target. Candidate tests
verify release and successful retry, not merely destructor invocation.

The normal harness used the unchanged fca port reservation and cleanup logic.
Its checks include MOVED for RESP2/3, CROSSSLOT rejection, global and sharded
PubSub, ASK/import, restart identity/data, real PSYNC/WAIT, replica reads, killed
master election, retained values, old-master rejoin and coordinated failover.
Recorded durations are diagnostics, not throughput or latency measurements.

Cargo reported Rust 1.100.0, O0, debug assertions and overflow checks. The actual
server features were `default,sentinel,timeseries,vector`; the Native dependency
features were `fixed-clock,json,key-watch,persistence,search,timeseries,vector`,
without the Native `default` marker. These are the tested fca feature sets, not a
claim about all later optional-capability combinations.

## Retained interruption and resumption

The first candidate build failed with explicit LLVM `No space left on device`
and exit 101. It produced no candidate test execution. Its incomplete helper
manifest is valid JSON; the separate outer queue manifest was truncated at
8192 bytes. Both original files and all logs are retained unchanged.

The resumed queue reused the completed parent counterexample and its frozen ELF
identity without rebuilding or rerunning the parent. It built the candidate once
using the root-owned tmpfs correctness cache. The cache was relocated with
per-file verification; this was not a cold-cache experiment. Versioned v7
helpers retained the O0/test contract, added atomic manifest replacement, and
froze cross-filesystem artifacts using copy-on-EXDEV with hash/size checks.
The actual candidate manifests record that copy path. This is not a claim of
power-loss-safe manifest writes.

## Evidence and remaining work

`evidence.tar.gz` contains original logs/manifests, the failed attempt, the exact
queues/helpers, source patches and complete bus-file snapshots, static reviews,
and the independent actual-result review. `files.json` records every member's
SHA256 and size; `archive.json` identifies the archive and source bases. No ELF,
compressed executable, reference binary, package cache or build cache is included.
The source packet reconstructs the tested common parent and guarded candidate
from the published fca base, and identifies the byte-identical publication files.

This is a correctness fix, not evidence that PR #158's performance task is
complete. Existing severe NX/hash/full-SET and other recorded regressions remain
open. No feature-off speedup, A/A difference, short failover duration or passing
functional test is treated as performance acceptance. Full current-head
correctness and equivalent-contract TCP/embedded performance review remain open.
