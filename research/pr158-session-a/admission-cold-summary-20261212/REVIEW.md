# Admission dormant summary: source assessment only

## Decision

**HOLD; not selected for product build or performance execution.** The small
draft has a defensible SC handshake and independent static review, but its
mechanism saves only four source-level Pause loads before the first control
use. It leaves both per-command executing SeqCst stores intact, adds a read
and branch forever after first use, and adds a publication obligation at nine
cold entries. There is no current ELF or timing evidence that justifies that
complexity or establishes a Pareto improvement. Keep this as a reviewable
counterexample-ready draft, not an adopted optimization or a reason to start
another default build. Root accepted this static architecture decision; it is
not a measured performance falsification. A different packed-state protocol
would be a larger redesign, not a proven substitute in this task.

Base: `3737fc35c8efe0d2ec1b2baa2989c8ba59e11959`, tree
`ad1ba607171d26c909f746cb6d6ece449edf5fd8`. Production changes are confined to
`crates/nazo-state-server/src/client/pause.rs`. No product, benchmark, compiler
or network/artifact operation ran. The three new Rust semantic tests are
source-only and have not been type-checked or executed. `rustfmt` was absent
from this executor's PATH (one exit127); no toolchain was installed.

## Existing work inherited

- Activity retention `89116c0de9fa2d7eaa199a72186ec73aa3b4c7f8` is rejected by
  the two actual parser-boundary controls in run `48950493631`; common
  `4d7e8698c117b78446fc056df0b53f5406e71756` passed. Existing report:
  `/workspace/scratch/9b095fa4a08b/activity-c776-independent-actual-audit/REPORT.md`.
- The two exact controls are
  `turn_pause_published_between_commands_finishes_before_next_frame_parse`
  and `turn_pause_starting_at_next_frame_parse_does_not_await_the_previous_command`.
  Both remain unchanged, along with the other turn, Lua and terminal tests.
  This draft never stores Activity in a pending turn or extends its lifetime.
- Tracking completion, tracking read-shell `923121d7`, Registry tick
  `36d060c7`, diagnostics/Stats and CPU work are separate existing research.
  This draft changes none of them, including H's current work.

## Exact protocol change

`Pause.checks_required` starts false and is monotonic. It is an "ever used"
summary, not the current enabled/disabled mode. `require_checks` either stores
true SeqCst or observes a preceding true with a SeqCst load. The true case
must not be replaced with a Relaxed observation: a subsequent publisher also
needs an SC edge before its state publication and drain.

After the original `record.executing.store(true, SeqCst)`, `admit_inner`
reads this summary SeqCst. False skips the script-phase, transition,
shutdown/failover and client-pause state reads. True executes the old checks
unchanged. The MONITOR check remains outside this optimization. Activity's
Drop, its SeqCst false store, transition test and unpark behavior are unchanged.
`admit_wait`, `admit_replication`, maintenance, runtime shutdown ordering,
receiver epochs, background registration and all existing wait kinds remain
unchanged.

Publication sites marked before their old nonzero publication:

| Entry | Original publication retained |
| --- | --- |
| `background_transition` | `transition=true`, then original drain |
| `failover_request` | nonzero generation |
| `failover_quiesce` | `transition=true`, then original drain |
| `shutdown_request` | nonzero generation |
| `shutdown_quiesce` | `transition=true`, then original drain |
| `shutdown_terminal_admission` | permanent latch, then `transition=true` and drain |
| `begin_script` | deadline and Running phase |
| `admit_inner` Exclusive branch | **before SCRIPT_PENDING**, then original transition/drain |
| `publish_pause` | original pause state publication |

`ScriptRun::drop` and the BUSY CAS only arise after an already marked script
entry. None of the resume/cancel/Exclusive Drop paths resets the summary.
Summary writes never replace a generation comparison or reopen the terminal
latch. F's late FULLRESYNC still enters the original background transition
before history/apply/storage; the marker does not acquire another lock.

## Concurrent argument and its limits

For an ordinary Activity let E be its original true announcement, R the new
summary read and D its original false announcement. For a cold publisher,
let M be the first true publication (or its later SC true observation), T
the original closed transition and S a successful no-activity scan. All
listed events use the existing/new SC order.

If R is false, monotonicity gives `E < R < M < T < S`. For a registered
Activity, S cannot miss E while D is absent. Therefore the command either
finishes before the successful scan or is included in the drain. If R is
true, it executes the unchanged checks. A false read concurrent with a
pending control may admit a command before the exclusive drain completes;
it does not permit that command to overlap the exclusive storage scope.

Publisher A may set true and pause. Publisher B must observe that true in
the SC order before publishing its own state. This is why the fast path in
`require_checks` itself uses SeqCst. All stored values are true after first
publication; a later completion cannot clear the bit under B.

Registration retains the existing clients mutex ordering. A Record already
registered before the controller snapshot participates in the scan. A new
registration after that snapshot acquires the same mutex after its release,
and its later activity/summary check cannot act as though the preceding
summary/transition publication had not happened. No unregistered hot path
or alternate receiver registration is introduced here.

The finite Python model checks only this SC boundary, including publisher
handoff. It is not a Rust weak-memory model, a wake/park proof, a Lua atomic
publication proof, or replacement for the original semantic suites. The
candidate preserves those mechanisms rather than claiming to re-prove them.

## Pure controls actually executed

`python3 -B research/pr158-session-a/admission-cold-summary-20261212/model.py`
completed four tests in 0.037s. Exact output is retained in `model-results.json`.

| Model | Complete feasible orders | Overlap violations |
| --- | ---: | ---: |
| First publication | 42 | 0 |
| Already used | 42 | 0 |
| A marks, B observes true then publishes | 77 | 0 |
| Unmarked publisher, rejected negative | 42 | 10 |
| Old owner resets the summary, rejected negative | 777 | 44 |
| Summary read moved before announcement, rejected negative | 147 | 32 |

The last mutation is an explicitly invalid event ordering. It does not claim
to enumerate all executions of a weaker Rust atomic ordering. Neither SC
store is weakened in the Rust draft. No old performance or parser-control
experiment was rerun.

Three new Rust source controls cover first Exclusive/terminal publication,
generation restore with a sticky summary, and independent MONITOR ownership
while the Pause summary is false. Existing Lua Pending/Running/BUSY, UNPAUSE,
parser, failed SAVE and receiver controls remain required and unmodified.

## Remaining costs and real activation history

| Source-level full-feature path | Original | Draft |
| --- | ---: | ---: |
| Per-command executing SeqCst stores | 2 | 2 |
| Dormant Pause checks, excluding MONITOR/Drop | 5 loads | 1 load |
| Ordinary open path after a control has ever run | 5 loads | 6 loads |
| MONITOR active check and Drop transition read | unchanged | unchanged |
| First cold mark | none | SC read + possible SC store |
| Later marked publication entry | none | SC read |

This is not only a Lua/PAUSE history. `pause_barrier` also routes CLIENT
UNPAUSE, MONITOR, role/slot controls and relevant EXEC through Exclusive.
Even an UNPAUSE without an active pause, a later-disabled MONITOR, or a
REPLICAOF NO ONE/control attempt can permanently end the optimized state.
ACL rejection precedes admission and does not set it. The draft does not
restore its optimization when a capability is subsequently disabled.

The benefit cannot be claimed for Native direct storage. TCP Memory P16
still has one Activity per command, and Embedded Commands/Request use the
same admission. Existing shared tick, Stats/CPU, argument allocation and
tracking paths are unchanged. Actual structure layout, generated atomic
instructions, CPU, P99, memory and hot-after-control behavior remain unmeasured.
