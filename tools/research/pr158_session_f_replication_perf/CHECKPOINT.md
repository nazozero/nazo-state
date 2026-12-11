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
- No full-service performance result exists at this freeze. No speedup or Pareto
  acceptance is claimed. The root session owns execution, findings and delivery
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
Memory 5s/Sync 10s, hard 180s per measurement and 6000s total. WAIT/window P99 has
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

Run the dedicated workflow once from this freeze. Preserve its first successful
or failed execution before interpreting effects. Full raw evidence and four
frozen ELFs are retained in the Actions artifact for 90 days; a separate native
artifact-preservation job commits non-ELF evidence and all exact identities to
`research/pr158-session-f-replication-perf-evidence-20261211`. Inspect `study.json`,
per-cell `cell.json`, raw protocol/CSV/histogram/accounting files and AA gates;
only passing AA allows AB. Root F then records findings and delivers to A.
