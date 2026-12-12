# Session A independent review of Lua acceptance candidates

Reviewed 2026-12-11. Read-only source and evidence review; no product build,
benchmark, shared lock acquisition, D-directory mutation, or remote write.

## Recommendation

- Bootstrap `1f3b0a9b364a73c8e0af93e94f136ab02427d8b7` is suitable for
  **integration validation**, with the finite resident-cache tradeoff retained.
  Its Memory EVAL improvement is independently reproducible from the retained
  raw records. This is not full-architecture or final Pareto acceptance.
- The worker panic receiver-close ordering and reactor dispatch-error isolation
  fixes in `023a278d4298d136e5e213a61ed87f5c45ca3e81` have real positive and
  production-reversal evidence. They can be accepted as correctness fixes.
- Do not equate those two fixes with acceptance of the complete lazy-worker
  lifecycle performance change. The latter still needs the cold concurrent
  ordinary-traffic boundary and its unstable TCP Write control resolved.
- Do not pull Selection or hooks into this accepted subset: Selection is
  unproved, and hooks has its own pending adverse-result repeat.

## Verified source and build identity

Both studies compare exact `3207c15d75d926846fde6d3e368d4de81a4dca3d` with
their named candidate. The current PR's `957537d3` catalog commit is not part
of either study. The study reuses the same absolute source and target paths
within each job and Rust 1.100.0. Actual rustc command records for core,
service library, and service binary all contain O3, LTO off, CGU128 and no
debug information. Actual core features are fixed-clock, json, key-watch,
persistence, probabilistic, search, timeseries and vector. Service includes
default, probabilistic, sentinel, timeseries and vector. This is a complete
service build under that profile, **not default ThinLTO performance evidence**.

Independent inventory checks found:

- Bootstrap ZIP SHA256 `1c9b9494475ac86c6a5ad57169cb9b9706019c1cd8d03ce0d642052af8dbff86`;
  1479 retained files match their sizes/hashes. Six named ELF files were
  intentionally excluded from upload and are not claimed retained.
- Lifecycle ZIP SHA256 `72b6bc70961e1f03e5e22212815591d6e9dad17bf8ca5718017c98875ff10a23`;
  1479 retained files match, with the same six intentional ELF exclusions.
- Worker controls ZIP SHA256
  `15d4e1d95120cd789b4426f441b45fb58085b93480c46b3439e644e6fac88d0a`;
  all 86 inventory files match.

The review independently recomputed all **672 raw performance rows** across
bootstrap and lifecycle (336 each): sample counts, requested duration floors,
all replies/final-state results, exact histogram P50/P99, throughput, target
and driver CPU/op. Every recomputed per-pair statistic agrees with the
published analyzer. `raw-recomputed.json` contains the retained recalculation.

## Bootstrap implementation

Production scope includes the server VM/library changes **and** the new
`nazo-lua-runtime::Function::try_dump_lua51` API and the `nazo-lua-vm` dumper
change. Do not import only the server hunk.

`Bootstrap(OnceLock<Vec<u8>>)` belongs to the existing service `VmCatalog`;
snapshot parsing has a separate temporary Bootstrap owner. It stores only
the fixed internal environment program. User source caching, function
library/upvalue lifetimes, storage commands and WAL publication code remain
unchanged. Every use loads those plain bytes into a fresh Lua 5.1 VM; no
Function, prototype, GC root or producer VM is retained in the shared cache.
The original BOOTSTRAP source text and its factory arguments are unchanged.
Full debug serialization preserves the synthetic environment binding and
reported error locations.

The optional dump counts bytes first, reserves exact capacity and charges it
to the producer heap, verifies capacity against 64 KiB, then writes without
growing the buffer. It declines size/budget/allocation rejection without
tripping or clearing the memory limit. It uses the source path on rejection.
Publication refunds the producer reservation while retaining the plain
buffer under its service owner: this is a disclosed finite resident cost,
not free memory. Concurrent first callers may each perform temporary dumps;
Only one result survives and losing Vecs are dropped. The service cap is
per owner, not a process-global 64 KiB cap.

The dumper also replaces the temporary line-info Vec with a fixed 128-byte
stack buffer. Output byte order is preserved. The Lua 5.1 bound does not
constitute a generic proof for Lua 5.5 undump/dump temporary costs.

Read actual latest-head correctness logs: two private Bootstrap tests and
three public tests passed, covering cold/warm EVAL/EVALSHA, source-error
identity, readonly globals, coroutine/GC behavior, independent environments,
library upvalues, SCRIPT FLUSH, RESP2/3, Memory/Write/Sync and reopen. The
separate `bounded-dump` job **149906724601** in run **48762788447** actually
checked out 1f3b0a9b and passed all three runtime tests in release mode. Those
cover producer lifetime, fresh environment binding, binary bytes/-0.0/error
traceback equality, quota refusal, and stack/heap restoration after host
unwind. The ordinary latest-head CI and release fault gates also succeeded;
they do not execute the new composed A/D tree.

## Bootstrap raw performance findings

Ratios below are candidate / parent, medians of three pairs. P1, one
connection, 0.5 seconds and at least 1000 samples. Embedded uses the command
API with four shards; TCP uses 32 shards. They are separate paths, not an
API-to-transport speed comparison.

| Path / mode / case | Throughput | CPU/op | P99 |
|---|---:|---:|---:|
| Embedded Memory EVAL const | 1.6924 | 0.5909 | 0.6124 |
| TCP Memory EVAL const | 1.5647 | 0.6330 | 0.6497 |
| Embedded Memory EVAL loop | 1.3375 | 0.7477 | 0.7626 |
| TCP Memory EVAL loop | 1.2840 | 0.7747 | 0.7999 |
| Embedded Memory EVALSHA loop | 1.3420 | 0.7451 | 0.7437 |
| TCP Memory EVALSHA loop | 1.2950 | 0.7692 | 0.7767 |
| Embedded Sync EVAL loop | 1.3414 | 0.7455 | 0.7492 |
| TCP Sync EVAL loop | 1.2958 | 0.7659 | 0.7722 |
| Embedded Memory FCALL loop | 0.9868 | 1.0134 | 1.0151 |
| TCP Memory GET | 1.0076 | 0.9912 | 1.0061 |

Memory EVAL AA observations are close to one and all three AB pairs show
large improvements; that narrow conclusion is supported. Small FCALL/GET
changes are not evidence of general gains. Embedded FCALL loop decreases
in all three AB pairs (0.9868, 0.9853, 0.9916 approximately); its AA has one
P99 ratio 1.541, so retain the adverse result without pretending it proves a
causal regression or silently cancelling it with AA.

Material limitations:

- TCP Write GET AA throughput ratios are **1.422, 0.616, 2.330**; its AB
  median 1.410 is not attributable to bootstrap. TCP Write EVAL loop AA P99
  median 1.249 is also unstable. These cells remain diagnostic.
- Cold EVAL const medians are 1.027 Embedded and 1.012 TCP. There is only one
  cold command per fresh process; no cold P99 claim follows. EVALSHA and
  FCALL first timed commands follow SCRIPT LOAD/FUNCTION LOAD during setup,
  so they are not first-Lua-use measurements.
- The original study was descriptive and has no encoded performance
  acceptance threshold. Its `valid=true` means evidence/contract consistency,
  not an A/A performance pass. A later repeat's thresholds cannot be applied
  retroactively as the original predeclared gate.
- Global alternation is not balanced per case. TCP Memory EVAL loop,
  Embedded FCALL loop, Embedded GET, Embedded FCALL GC, and TCP Write GET
  have all three pairs in one order. Longer balanced repeat/integrated review
  should preserve this qualification.
- Server logical CPUs 0,1,2 and client CPU3 are disjoint masks, but CPU1 and
  CPU3 share physical core 1 according to retained CPU info. No isolated
  physical-core or dedicated-host claim is supported.
- Service ELF is 75,765,608 -> 75,785,200 bytes (**+19,592**). Cache residency
  has a 64 KiB per-owner upper bound. TCP Memory EVAL-const RSS/PSS medians
  are 1.0150/1.0160; no universal memory reduction.
- Performance-panel Embedded Write/Sync reopens are normal close/reopen;
  TCP performance rows explicitly have no reopen. Product CI has additional
  TCP/recovery/fault evidence, but the performance samples alone do not prove
  crash or power-loss durability.

## Worker correctness versus lifecycle optimization

The two production-reversal controls are real, not expected compiler or
timeout failures. Candidate passes both in fresh processes. Keeping tests
and injection hooks identical:

1. Removing `drop(receiver)` before release/wake makes the second dispatch
   unexpectedly succeed. The ordinary test-thread assertion fails at
   work_tests.rs:254, exit101, 0 passed/1 failed. The intentionally injected
   worker panic is not used as the oracle.
2. Restoring reactor `dispatch(...)?` closes an unrelated already admitted
   ordinary connection. The test receives ConnectionReset at request
   read_exact (line312) with a backtrace to its ordinary SET (line367),
   exit101, 0 passed/1 failed. This reversed run fails in the initial-start
   branch; the candidate's pass covers both start failure and disconnected
   existing sender branches.

Actual fixes to retain together: close the receiver while still holding the
claim before unwinding; release busy and wake waiters on dispatch failure;
drop the rejected connection/permit and return its slot to the reactor,
without unwinding the entire reactor. A disconnected existing OnceLock
sender stays disconnected. The change does not recreate a crashed VM.

The rest of lifecycle adds lazy worker startup, lazy per-reactor Completions,
and a successful-dispatch counter. It has plausible and observed warm TCP
benefits (Memory FCALL const 1.733 throughput; FCALL loop 1.152) but does not
yet establish no cost transfer: startup now occurs on the first Lua-reactor
path, and no concurrent ordinary-traffic first-use distribution is present.
TCP Write GET AB is adverse (throughput median **0.5329**, CPU/op **1.6622**,
P99 **1.3143**) with an independently unstable AA (throughput median2.0048).
Do not discard the adverse cells or call this a confirmed whole-lifecycle
Pareto improvement.

## A owner/view integration requirements

Bootstrap is largely orthogonal to `EngineSource`/`PersistedView`: preserve
A's neutral replay paths in script.rs and both protocol module additions
(`catalog_family`, `lua_bootstrap`, later NativeTS). The bounded runtime/VM
changes are required dependencies.

For complete lifecycle integration, preserve owner ownership rather than
putting a borrowed view in an Arc:

- `reactor::run<E: EngineSource + Send + Sync + 'static>` receives `&Arc<E>`
  and `&Arc<Waiters>`; project once around the existing complete event loop.
  Keep an outer owner reference available to lazy dispatch.
- admission passes `&db` and removes its outer projection; reactor serve
  also delegates projection to run. No new Arc clone per ordinary command.
- A `runtime::bind` is the integration location for D's configure-before-Arc
  and removal of eager install; do not restore follower-owned runtime bind.
- `Executor::sender_for`, dispatch, and install accept owner `EngineSource`;
  the worker keeps `db.with_engine` around its existing entire receive loop.
  Preserve the static owner/View MAY_BLOCK and ATOMIC_COMMANDS distinction.
- Re-run common worker oracles and the 48-cell SyncGroup recovery contract on
  the actual composed tree. Neither D's tests nor A's individual CI proves
  that combined lifetime/drop ordering automatically.

## Withdrawn notifier concern after complete control-flow review

The initial review inferred a possible claim leak from the `io::Result` type
of offload's `pubsub.notifier()?`. Rechecking the complete initialization
chain on both A's owner/view source and D's lifecycle source excludes that
failure path under the current production invariants:

1. Every reactor starts with all peer slots empty and one local Delivery.
2. A new Connection must successfully execute
   `record.bind_notification(&pubsub.notifier()?, index)` before `poller.add`
   and before it is stored in `peers[index]`.
3. The only other insertion of an occupied peer is a script completion;
   that connection necessarily came from a previously admitted peer in the
   same reactor, whose Delivery already has its notification pipe.
4. Delivery.pipe is private and only transitions from None to Some. It is
   never taken, reset, or replaced during that reactor's lifetime. Offload
   uses this same Delivery. A remote Delivery also returns an existing Arc.

Therefore an actual admitted peer's offload call only clones the established
Arc; it cannot enter wake-pair creation or nonblocking setup again. This is
a statically excluded concern, **not a current bug or outstanding repair**.
No production defensive change, build, or test injection of an unreachable
state was performed. The bootstrap acceptance and the two proven worker
fixes above are unchanged.
