# Research journal

## CP0 — isolated recovery and model selection

Read Issue #29 and its fixed parent contract, task, verification runbook,
frontier derivation, four-event witness and source manifest. Confirmed the
Issue's parent is `e4743a0...`, superseding earlier informal context. Created
an independent checkout/branch at that exact commit. No other live track was
read or changed. Read #7's durable publication obligation as a task antecedent.

Rust 1.100.0 is installed in the execution environment; the compiler reports
commit `0ef1bc386059596dada8fb65b50425aab2ea637a`, 2026-11-09, LLVM 23.1.5.
Source is pinned to Edition 2024; the inherited production manifest remains
outside this research's scope.

Delegated bounded-recourse mathematics, stable certificates, and primary
literature/skeptical review to disjoint directories. Root will implement the
smallest construction and an independent validation boundary. First expensive
work must wait until this recovery checkpoint is pushed.

## CP1 — sharp recourse theorem, stable certificates, frozen Rust prototype

CP0 is remotely recoverable at
`e4a0cfba12cebefd7ebd0367bab08ded98932cf9`. Shell Git push had no credentials;
the authorized GitHub Git-data connector published the exact same source tree.
All subsequent checkpoints use that authenticated connector with expected-head
checks. No credential or permission workaround was used.

The mathematical track proved a matching upper/lower bound: for r>=1, budget r
suffices through 3r+2 arrivals and fails by 3r+3; the minimum budget is floor(N/3)
for N>=4, zero for N<=3. A separately written minimax checker and policy checker
support the proof, including all width-two natural presentations through n=8.

The permanent-prefix lemma supports a local immutable Run/Concat construction.
The certificate track proves exact old-version meaning, query-relative portal
compression limits, a frozen ordinal-base factorization, and abstract durable
dependency-cut invariants. Compact finite receipts and primary-source review
are retained. General dynamic coloring, persistence and known frontier/logging
techniques are credited; no worldwide novelty or engine performance claim.

The first Rust 1.100.0 / Edition 2024 implementation compiled with -D warnings;
two focused unit tests passed. It uses actual parent-handle certificates rather
than a free order oracle, creates at most eight representation nodes per event,
and charges membership/prefix search. Two independent static reviews found no
model-level defect. Full finite Rust/oracle comparison is still pending at this
checkpoint. Its frozen source, checker and plan are committed before that run.

## CP2 — accepted first Rust construction; stronger representation hypothesis

CP1 was pushed at `fcbe1087c2e3892b1f3125ba1850522ebeb54c1f` before the bounded
Rust/oracle run. It passed all 17,344 width-two natural presentations through
eight events, replaying 134,725 insertions, 1,051,715 principal membership
answers, 1,213,574 retained-snapshot ideal decodes, and 2,103,430 cross-version
union/intersection cases. These are exhaustive finite mathematics/prototype
checks, not hardware measurements or a proof of arbitrary-size correctness.

The fixed-orientation policy also has an elementary amortized bound: every
event changes its conceptual stream at most once; total changes are at most
max(0,n-3), attained by a long-tail example. This does not contradict the sharp
worst-step recourse theorem. The proof and independent history ledger are in
`math/`.

Root derived a stronger representation hypothesis from the permanent colored
prefix: all ideals are either a natural arrival prefix or two permanent color
cuts. It may remove tree roots and linear-depth traversal entirely. The frozen
plan `FROZEN_PROTOTYPE_PLAN.md` specifies a dense row backend and a uniform-run
backend, complete parent-certificate accounting, independent acceptance and
failure scope. New Rust implementation/acceptance remains pending here.

## CP3 — two rootless refinements and frozen cross-implementation acceptance

CP2 is `592e804db9ef5f26b5107a37fbf61fd13d425bcd`. Independent mathematical
checks accepted Prefix/FrozenCuts, including every old ideal, mixed versions,
run/dense equivalence, partial record staging and the distinction between a
causal principal ideal and a chronological prefix. The separate Rust source
`frozen_cuts.rs` compiled with -D warnings and passed three targeted tests.

Further derivation removed normalization and the color index: event stamps
are two immutable exclusive thresholds; generated certificate membership uses
principal-stamp comparison, and max/min give exact union/intersection. The
complete proof is in `certificates/THRESHOLDS.md`; independent checks include
the full finite generated algebra through eight events (16,016,062 join/meet
cases), plus a separate source-review checker. The argument explicitly relies
on generated provenance. Raw numbers can violate it; generated empty ideals
also have unequal encodings, so semantic equality/inclusion is not claimed.

`pair_clock.rs` compiled on exact Rust 1.100.0 and passed four targeted tests.
It stores one two-word stamp per event plus two control levels; no color runs,
rows, expression roots or tail scans. `check_refinements.py` is frozen before
running the independent Rust comparison for dense, runs and pair backends.
Initial budget is 60 seconds. Full Rust acceptance and structural family
counts remain pending at this checkpoint.

Source review confirmed that adaptive width-two two-chain covering and its
relation to online dimension are prior work. The repository records the exact
costed derivation and limitations without claiming their underlying existence
as a new theorem. Complete-prefix clock replay and sparse durable-ideal recovery
are distinct obligations; the latter has not been supplied by these stamps.

## CP4 — all three rootless Rust backends accepted

CP3 was pushed at `4fe453d2c264db897307f13c7646553e29054c1e` before execution.
The independent external checker passed 17,344 traces for each dense, runs and
pair backend, 3,155,145 principal membership answers, 6,310,290 cross-version
union/intersection cases, and 1,213,574 pair-clock historical ideal decodes.
The pair stamp is 16 bytes on this x86_64 host. This excludes container metadata,
native effects, ID mapping and durable record framing.

Two independent source reviews accepted the pair implementation within its
generated-domain contract. The first proof-checker also exhausted nested
max/min closure, preserving noncanonical empty and fabricated-raw-input
counterexamples. Complete-prefix replay has a proof; sparse recoverable ideals
still need a separate continuation algorithm and evidence protocol.

The next bounded operation-count run is frozen in `run_operation_counts.py`:
two families, N=1,024 and 65,536, three backends, at most 30 seconds per child.
It measures record counts and index probes, not elapsed hardware performance.
This discriminates the dense tail-binding burst, immutable run alternative,
and pair method's complete removal of color-index maintenance.

## CP5 — reproducible research handoff and the next recovery obstruction

CP4 is `48515b295b2a6d3230520e52b83136d92f6d09ed`. All 12 structural-count
cases passed. At N=65,536 the Dense long-tail step creates 65,534 auxiliary
color rows, Runs creates two run records, and Pair creates no color-index
records; each independently creates the new event certificate. Pair keeps
one 16-byte stamp per event and zero old-stamp rewrites. Counts exclude allocator
relocations and are not latency or throughput measurements.

The final focused recovery work proves complete-prefix replay and at-most-two
closure-equivalent predecessor heads (3,217 independent cases), and a general
first-hole width-drop lemma (96,427 proper-ideal cases through six events).
The saved sparse-recovery counterexamples show why old generator controls,
surviving effect stamps and accepted-ID high water cannot be interchanged.
Continuation from a sparse recoverable ideal is the next exact task in #29.

Added the Chinese report, English entry, portable runbook, root review, exact
compiler/host record and complete source/receipt manifest. Source binding and
scope checks pass. The branch remains independent, Issue #29 remains open,
and no main merge, physical durability implementation or full-engine performance
claim is made. All research artifacts are compact sources/proofs/receipts;
temporary binaries and bytecode caches are not retained in Git.
