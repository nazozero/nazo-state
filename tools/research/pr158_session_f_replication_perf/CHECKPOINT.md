# Session F replication research checkpoint

## Identity and status

- Product parent: `b266f875110e982443b9a03512973e52739253b2`.
- Product candidate: `03faf3de748948bbdf0a33b5de83edbedd969618`.
- Independent branch: `research/pr158-session-f-replication-perf-20261211`.
- Last controller implementation: local `28bee7da44dd2e9319288429d23d837e6cfa62fd`.
- Workflow retention milestone: local `90871f72ed6d53a30770da3525c248e115d995eb`.
- The freeze commit containing this checkpoint is the current harness identity;
  CI records its actual HEAD and tree. Local-to-remote commit remapping preserves
  exact trees and is recorded by the root session F checkpoint.
- The original uncommitted harness became inaccessible with its execution mount.
  These tools were newly implemented from the reviewed design after native Git
  recovery. They are not a byte restoration. No completed experiment was rerun.
- The old protocol has 14 completed AA cells and one budget-rejected partial
  cell, but no complete AA matrix and no AB result. The newly registered
  collection budget has not run. No speedup or Pareto acceptance is claimed.
  The root session owns execution, findings and delivery
  to A; this branch does not merge PR #158 or open another PR.

## Inherited valid product evidence

Candidate CI [48799332549](https://github.com/nazozero/nazo-state/actions/runs/48799332549)
ran all seven named `replication::primary::backlog_tests` successfully in the O0
correctness job. That server library result was 174 passed and one ignored.
The release-correctness job also succeeded; optimized/native-service jobs were
skipped. These results are not execution evidence for the new research ELFs.

The product change replaces linear backlog filtering with the first logical
chunk whose end exceeds the offset. Arc ownership, locking, clipping, ACK/WAIT,
1MiB history and persistence policy remain unchanged. A whole-history read may
pay an extra search; standalone and read cases preserve possible regressions.

## Frozen eight-case panel and gates

Memory standalone GET/SET/MIX50; Memory primary plus real Nazo follower
GET/SET/MIX50; strict native Sync standalone SET; strict native Sync primary
plus follower SET. Both arms retain full default features. Profile is Rust
1.100.0, O3/LTO-off/debug0/CGU128, explicitly not default ThinLTO. Build targets
are independent and initially absent; real workspace artifacts must report
`fresh:false`, with actual core/library/binary rustc commands and identities.

Each window contains 32 P16 batches, 512 data commands, 64 keys and 32-byte
monotonic-generation values. Replicated windows use the writer's WAIT and a
separate bounded global-prefix observation. All requests are capped at 128KiB;
actual cursor movement at 512KiB. Minimum 1000 windows/32000 local samples,
Memory 5s/Sync 10s, hard 600s per measurement and 18000s total. The execution step
is limited to 330 minutes within a 360-minute hosted job. WAIT/window P99 has
limited tail evidence at its minimum; local P99 cannot replace it.

Memory has 32768 fixed changing writes to the same 64 keys. Stable INFO must prove
1MiB history and eviction; no adaptive additional priming. ROLE, online roster,
replication identities, both transport CLIENT identities, ordinary replies,
raw histograms/offset CSV, and independent final-generation bytes are checked.
Sync kills both original processes and independently reopens both native stores
without replicaof, verifying the measured generations. This does not claim
physical power-loss evidence.

Six balanced AA pairs in every case must complete before any AB. Median bounds
are throughput and service/client/total measured process CPU [.95,1.05],
local/window/applicable WAIT P99 [.85,1.15]. Additional max/min ratio bounds are
throughput/total CPU 1.20 and local/window P99 1.50. Every raw pair remains.
Any required failure stops with zero AB; no retry, deletion or threshold change.
The dedicated runner pins four separate logical CPUs and records actual topology,
process clocks, endpoint RSS/PSS and raw steal counters. CPU accounting includes
controller/observer work and is slightly wider than the driver's seconds.

## Counterexamples and tool evidence

- Shared Cargo targets can falsely reuse the candidate: separate targets and
  actual compilation are mandatory.
- Repeating x/y values returned to warmup state every window and could conceal
  loss of measured writes: generation values and independent replay replace it.
- Six ratios [.1,.1,.1,1.9,1.9,1.9] have median 1: the dispersion gate rejects them.
- INFO is a global cursor, while WAIT is connection-local: global-prefix polling
  is separately bounded, counted and never mislabelled as WAIT failure.
- `first_byte_offset=1` does not prove eviction: the actual interval and first>1
  are required, with stable published-field observations.
- Six actual lightweight Rust controls and nineteen Python synthetic controls
  passed. `driver-controls/` retains the original first compilation error and
  successful raw logs; `controller-controls/` retains both control milestones.
  These are harness controls, not database/performance measurements.

## Next action and evidence locations

The first frozen harness was `9a055e56af697487f5048dc92e2cb66c64343154`, run
[48815681613](https://github.com/nazozero/nazo-state/actions/runs/48815681613).
At 2026-12-11 15:44:16 UTC it failed after the parent Cargo command returned zero:
the artifact parser incorrectly treated Cargo `-vv` build-script stdout as JSON.
The first such line was stdout line 3, `[proc-macro2 1.0.107]
cargo:rustc-check-cfg=cfg(fuzzing)`. Candidate construction and measurement had
not started: **AA=0, AB=0**. This is a harness compatibility failure, not a product
compile failure or a performance result; the original failure remains intact.

Artifact `16539997228` contains all 35 original files (140208 bytes), with ZIP
SHA-256 `c87a4d82c71398f5944a143942603f544b80c457dcb55b1321b133b14bbb5e26`.
The independent native preservation job `150095101783` succeeded and committed
all 35 non-ELF files at `e1dd318381bdb57a1242662475e06a0bbda60183` on
`research/pr158-session-f-replication-perf-evidence-20261211`, under
`research/pr158-session-f/20261211/replication-perf/runs/48815681613-1/`.
All committed raw blobs were rehashed against the downloaded originals before
push. No frozen ELF had been copied before this parser failure.

The follow-up parser accepts only explicit `[crate semantic-version] ` lines as
the Cargo verbose build-script channel and records their exact text and line
numbers in each arm receipt. Unknown non-JSON and malformed JSON still fail;
the one successful build-finished, fresh compilation, complete features,
research profile and real rustc gates remain unchanged. Offline replay of the
actual original log verified 163 artifact records, 182 verbose lines and all
three real product rustc commands. Unknown-text and damaged-JSON controls were
rejected. `parser-controls/20261211-cargo-verbose.json` binds these controls to
the original log hashes. No database or product build ran during this repair.

After that repair, run
[48818523513](https://github.com/nazozero/nazo-state/actions/runs/48818523513)
passed both exact builds and completed 14 AA cells. The fifteenth cell,
`AA-00-sync-replicated-set-B`, used the parent ELF and failed the original 180s
deadline with only 696 complete CSV windows (356352 implied data commands).
It did not complete after-barrier accounting, final-state verification or Sync
reopen. AB remained zero; these missing gates cannot be retrospectively filled.
Original artifact `16542867501` has SHA-256
`fa5adebd93dbdf07b963b7b9d30a282f17461437ef66cc9ea48aad966c9c433a`;
native evidence is `ebe64615f4a9e7548b76aa99475d03833c4f2ad2`, under
`research/pr158-session-f/20261211/replication-perf/runs/48818523513-1/`.

The next protocol is a new resource registration: 180→600s per measurement,
6000→18000s total collection/build budget, 330-minute execution step and
360-minute hosted job. This increases collection/watchdog capacity, not AA
quality bounds or accepted semantics. It keeps all eight cases, 1000-window /
32000-P16 minima, six AA and six AB pairs, complete features/profile, fixed
products, one writer and all correctness/Sync checks unchanged. The unchanged
5s prefix deadline and 6s socket limits remain. The registration commit skips
CI; root must independently trigger the next execution after review.

Start from zero and collect all 96 AA cells anew; only passing the complete AA
matrix allows all 96 new AB cells. Do not splice in the old 14 cells or rescore
the 696-window failure. Keep every original raw result. At the observed rates,
approximately 195 minutes including the two builds is a planning estimate, not
an acceptance result or a guarantee that every cell could consume 600s. The
18000s global deadline remains binding.

Preserve the new protocol's first successful or failed execution before
interpreting effects. Full raw evidence and any four
frozen ELFs are retained in the Actions artifact for 90 days; a separate native
artifact-preservation job commits non-ELF evidence and all exact identities to
`research/pr158-session-f-replication-perf-evidence-20261211`. Inspect `study.json`,
per-cell `cell.json`, raw protocol/CSV/histogram/accounting files and AA gates;
only passing AA allows AB. Root F then records findings and delivers to A.

## New complete execution authorization

2026-12-11T16:33:07.020158+00:00 — F independently reviewed the frozen budget-only diff, verified the published registration 60ae21e829f3666f8f6567e2a41f4bd7889a2f58 / tree0b7311d3c1ab3f5d35efc43c5859c62dd7f69d3a by native Git, and authorizes one new complete execution. All earlier failures remain. No cells may be reused and no results have yet been observed under this new registration.
