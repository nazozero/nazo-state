# Independent implementation and experiment review

## Status before measurement

Review opened on 2026-11-28 UTC, before any benchmark result was accepted. The
reviewer is the separate `/root/prior_art` agent, which authored `PRIOR_ART.md`
but none of the candidate implementations, workload driver, runners or summary
script. This is an independent **agent** review, not an independent human review.
No other research branch, parallel researcher's Issue or candidate artifact was
consulted.

**Current disposition after corrections:** the scoped measurement plan is
accepted for a frozen, pushed research screen, conditional on retaining the
matching compiler/build provenance and validating the resulting manifests and
complete rows. R1–R6 have been resolved or explicitly scoped as recorded in the
follow-up below. R7–R9 remain interpretation limits. No measured superiority,
originality or merge approval follows from this disposition.

**Initial disposition:** the reviewed prototypes have no identified exactness
defect under their documented single-threaded `u64` dictionary contract.
Experiment acceptance is pending the concrete runner corrections below and
review of the final frozen source. This does not certify production readiness,
originality, superiority to a full engine or correctness on every possible
execution. It authorizes no merge.

The fixed production baseline is
`306d40af3cbf2fa591ddc7735064078ce2000903`. The worktree HEAD when this review
started was `a9aa9e710b272a8cbd3ddf3d06f7ded07403f5ff`; relevant worktree edits
were in progress. Therefore the file hashes below, not HEAD alone, identify this
initial review. Corrections made during review must be recorded separately.

## Scope and evidence

Read `src/lib.rs`, `src/pages.rs`, `src/rank.rs`, `src/main.rs`,
`scripts/run.py`, `scripts/summarize.py` and `scripts/engine_controls.py` in this
research directory. Also read the relevant baseline paths in `src/store.rs`
and `benchmarks/src/{main,runner,backend}.rs`, and the team's frozen derivation,
prior-art audit, status and runbook. The engine review covers the paths selected
by `engine_controls.py`, not every mode of the existing benchmark package.

The review independently examined control flow, exact identity reconstruction,
ownership, loop/oracle construction, accounting and failure recovery. Root
reported 13 passing library tests; the workload author reported a passing
`contract_oracle_agrees_with_reference_and_all_controls` test across all ten
backends, scenarios and wrapped seed cases using actual Rust 1.100.0. Those
executions are **reported test evidence**, not tests independently rerun by this
reviewer. A redundant compile/test run was deliberately avoided while the
authors were preparing the final checked build. There have been no performance
measurements by this reviewer.

Initial source fingerprints, captured at `2026-11-28T17:22:04Z`:

| File | SHA-256 |
|---|---|
| `src/lib.rs` | `7ce78fee80af3588708041c94c0eaa1206b4efb4e99b5b2c9ba8934334575ff3` |
| `src/pages.rs` | `5327ea303d8f8e64b4614b08f7c3cd5930d43612f49212a016bd570dcd5321bd` |
| `src/rank.rs` | `00df5d8e1c6466dab227813416269dc77c5b4c1969b79f97f0808c0a617cfc28` |
| `src/main.rs` | `4f4d9edfb83e862d2a3ea05fbc3f3be540f9b378f077ea2aa9a57509863ec9df` |
| `scripts/run.py` | `5213888e98d46929bfa02d58ea582b74223a6e89add883c2855455991edf2326` |
| `scripts/summarize.py` | `142a4cc8ebf180fbfca1d09708b9476fdf23866a3334093490ad4ec3cde9df17` |
| `scripts/engine_controls.py` | `eabdc6211ef814caafda06ee60f3c51d08a75f115ac52d099785e6a75a7cc5e5` |

## Findings and required dispositions

“Blocking” here means blocking acceptance of the affected experiment or claim,
not an identified memory-safety defect. Severity is relative to this research
stage.

| ID | Severity | Finding | Correction / acceptance condition | Initial status |
|---|---|---|---|---|
| R1 | Medium; blocks a multiple-dataset robustness claim | Original keys were `mix(seed + i)`. Consecutive small seeds share `n-1` of `n` keys; changing their permutations does not provide five distinct placement datasets. | Derive a dispersed base from the seed, then use disjoint translated intervals for hits and misses. Describe these as seeded layouts, not IID samples. | **Code correction observed:** `base = mix(seed ^ 0x6a09_e667_f3bc_c909)`. Root independently found the same issue. |
| R2 | Medium; blocks dependable resume | Both runners originally treated any parsed `trial_order` / `order` as a completed trial. A truncated or corrupted final CSV row could be skipped on resume without checking its identity or completeness. | Validate schema, required fields, unique ordered trial identifiers, exact requested job identity, counts and oracle/invariants before skipping. Explicitly reject or safely repair incomplete tail records. | Authors implementing; final review pending. |
| R3 | High for combined result interpretation | Original summary grouped only by `(tier, backend, scenario, n)`. Inputs with different iterations, warmup, CPU, source or binary could silently contribute to one median. Missing seeds/repeats and duplicate inputs were not rejected. | Validate manifests and complete trial coverage. Separate incompatible configurations or reject them; require matched seed/repeat coverage for backend comparisons. Never pool old/new binary results under one cell. | Workload author implementing; final review pending. |
| R4 | Medium; blocks reliable engine restart after timeout | `subprocess.run(..., timeout=120)` kills the benchmark process on timeout but does not by itself kill its Valkey descendant. Abrupt termination bypasses Rust `Drop`; a leftover server can consume resources during subsequent trials. | Run the owned trial in a separate process group/session and clean up the whole owned group on timeout/error, without touching unrelated processes. Preserve failure diagnostics. | Root implementing; final review pending. |
| R5 | Medium; blocks provenance/restart acceptance | A manifest must identify and continuously guard the actual source, binary and compiler used. A binary hash alone cannot identify source edits; querying an unrelated `rustc` on PATH cannot establish the build compiler. | Retain the exact compiler/build evidence and source/binary fingerprints; verify unchanged inputs before each trial and on resume. Freeze/push the reviewed state before long measurement. | Authors extending provenance guards; final review pending. |
| R6 | Medium for allocation-cost interpretation | Growth constructed the empty map before starting the timer. `PageMap::with_capacity(0)` already allocates 256 pages, or 16 KiB of primary storage, while an empty hashbrown table need not allocate buckets. | Either time construction too or explicitly label this **post-construction insertion/growth** and expose the initial reserved storage. Do not call it total allocation cost from an unallocated state. | Author choosing explicit scope and initial-space disclosure. |
| R7 | Scope limitation | Papaya creates/pins a new guard for each dictionary API call. This is a legitimate usage pattern, but guard reuse can define a different cost profile. scc uses `HashMap`, not its read-oriented `HashIndex`. | Label the precise adapters and concurrent-map tier. Do not present them as each library's best tuned read performance or evidence of concurrent superiority. | No code change needed for the stated contextual control. |
| R8 | Attribution / novelty limitation | Fixed XOR partner borrowing is an eight-slot super-bucket with logical home parity encoded through physical half plus ownership. A paired-versus-unpaired win alone does not isolate a new routing principle. | Treat it as a layout tradeoff. Add an ordinary eight-slot control before attributing gains specifically to the ownership/borrowing policy, or avoid that claim. | Scope restriction; not required merely to observe the frozen comparison. |
| R9 | Scope limitation | Separate engine results include different implementations of an equivalent requested operation: native integers versus numeric strings, locks/transactions, and Valkey transport/protocol. | Keep full-engine rows separate from dictionary rows. State the selected workload semantics, closed-loop conditions and CPU budget. Do not subtract network cost or infer a new full-engine improvement from an unintegrated prototype. | Script/runbook already establish separate context; preserve it in results. |

No benchmark should be rerun merely to obtain a favorable result. If a runner
or workload correction changes executed behavior, freeze a new configuration
and retain the invalidated configuration's reason rather than mixing its rows.

## Exactness and ownership review

### Page and word encodings

The permutation in `lib.rs` is composed of reversible xor-shifts and odd
multipliers modulo 2^64. The supplied inverse tests support the exact mapping
argument; statistical hash quality and collision-attack resistance are separate
questions. The public deterministic permutation is not a keyed-hash defense.

For `B = 2^b` pages, the identity decomposition is `mapped = (q << b) | home`.
With `B >= 256`, `q` needs at most 56 bits, fitting each packed seven-byte
residue. Both primary layouts have a compile-time 64-byte size assertion and
64-byte alignment. The word layout's `(q << 2) | 2 | borrowed` has an explicit
occupied bit, distinguishes a zero residue from an empty lane, and retains the
same exact identity information as the packed layout. This is an encoding
ablation; there is no measured SIMD or one-cache-miss claim at this stage.

Unborrowed lookup checks the home page's unborrowed lanes; borrowed lookup
checks only borrowed lanes in `home ^ 1`. On growth, the logical old home is
`physical_page ^ borrowed`, so reconstructing the mapped key preserves its
identity before computing the new home/residue. Overflow stores the full
mapped identity and verifies equality. An overflow update is checked before
placing a new key into a newly vacant primary slot, avoiding duplicate live
copies after deletions. Removal clears both occupancy and ownership in the
packed case and the entire certificate in the word case.

Deletion does not refill primary holes from overflow. Therefore overflow can
remain populated even when the primary table has substantial free capacity;
the existing adversarial deletion test records this behavior. It is a real
performance/space limitation, not a dictionary correctness defect. Measure
rotation/deletion scenarios rather than extrapolating fresh-build occupancy.

### Rank layout

`rank = popcount(occupied & ((1 << group) - 1))` selects a group's start.
Sorted residuals distinguish all keys within the same page and group. Insert
and remove adjust the starts following the changed group; deleting its last
entry also removes its start and occupancy bit. The pre-mutation `u32` bound
protects representability of page-local starts.

Growth reconstructs each full mapped identity from old page index, group and
residue, redistributes it, sorts the new page entries by group/residue and
rebuilds starts. Owned generic values move rather than duplicate. Normal Rust
borrows prevent retaining a reference across an exclusive structural mutation;
the implementation does not promise stable addresses of inline values.

The performance bound depends on actual page population `m`: insertion/removal
can shift `O(m)` entries, and a concentrated key set can make `m = n`. Growth
includes sorting: `O(n + sum(m_i log m_i))`, not a demonstrated unconditional
linear-time rebuild. “Bounded movement” in the original question must not be
reported as an achieved constant worst-case bound. Nested allocations owned by
generic values are excluded from `reserved_bytes` and must be counted separately
if a future comparison uses such values.

## Operation contract and measurement review

All dictionary adapters consume exact native `u64 -> u64` operations. Hashed
adapters use the same deterministic permutation; BTreeMap retains ordered key
comparisons. The baseline contextual adapter's capacity is total requested
capacity divided across its 256 shards, not 256 times that request. The candidate
API has no TTL, locking, transaction or persistence semantics.

Input construction and the expected result are outside timing. Payloads encode
a key cycle, so the dependent-hit case uses the actual returned payload as the
next lookup key. It is not a disguised sequence of independent requests. Hit,
miss, churn, rotate and growth counts are consistent with their oracle. Churn
and rotate each count a removal and an insertion as two API calls. Rotate uses
disjoint twins, alternates membership on each complete pass and handles a
partial final pass in its final-content verification.

The digest consumes both presence and copied payloads. It uses a commutative
sum, so it is not a proof of each intermediate returned value by itself. The
separate differential tests, structural tests, final per-key checks and absent
twin checks provide additional evidence. This is sufficient for a small
research screen when described accurately; it is not exhaustive verification.

The timer includes loop, black-box and digest costs, and returns aggregate
elapsed nanoseconds per API call. Equal instrumentation does not make its
absolute cost negligible. A median across trials is not a request latency
percentile. Independent-hit traffic allows more overlap than the dependent-hit
chain; report both without identifying either aggregate as hardware load
latency. PMU counters are unavailable in this environment, so cache-miss
reductions cannot be asserted from timing alone.

Separate processes, fixed CPU affinity, randomized trial order and explicit
warmup are useful controls. They do not establish exclusive host ownership,
fixed frequency, cache isolation or independent identically distributed trials.
Multiple seeded datasets address one source of variation, not all host noise.
If differences are comparable to observed trial variation, report the outcome
as inconclusive for that workload rather than declaring a winner.

### Memory accounting

The candidate counters include their inline header, primary storage and actual
owned vector/overflow allocation capacities. Hashbrown reports its own table
allocation plus wrapper size. Unknown counters for contextual engines and
BTreeMap are blank. The reported number is **reserved container storage**, not
allocator-attributed bytes, peak memory or process RSS.

Unused capacity, overflow and retained capacities after deletion count, as they
should. Allocator metadata, recursive payload heaps, workload input arrays and
simultaneous old/new allocations during growth do not count. The page table's
logical occupancy `n / primary_slots` differs from physical primary occupancy
`(n - overflow_len) / primary_slots`. Both are needed to interpret a compact
primary representation that spills records elsewhere. No total-space win may
be inferred from the primary 64-byte page alone.

### Separate engine controls

The selected baseline runner performs borrowed byte reads, live TTL reads,
owned overwrites, signed increments, NX decisions and valid two-key increment /
decrement pairs. It checks operation errors; increments additionally verify the
total increase, and pair transactions verify preservation of the total. Those
totals are useful invariants but do not independently prove linearizability or
all failure-path semantics. NX rejects count as successful decisions, not
successful claims; retain claim/reject counts beside throughput.

Valkey is an owned loopback server, pipeline one, with client and server inside
the inherited CPU-affinity budget. The reported total CPU/RSS/PSS combines
client and server observations. Resource peaks sampled every 100 ms can miss
short peaks. Closed-loop sampled latency is not an open-loop arrival-latency
distribution. The one-second default measurement is a short configuration
screen, not evidence of long-term stability or maximum tuned engine throughput.

## Novelty verdict at this checkpoint

The primary-source mapping and its scope conditions are in `PRIOR_ART.md`.
Quotienting/address-derived key bits, occupancy/rank indexing, dense payload
storage and bucket capacity sharing are established mechanisms. H1, H1b, H2
and H3 remain experiments about specific representations and tradeoffs; none
currently demonstrates a new data structure. H4 supplies an indistinguishability
counterexample for its specified metadata-free relocation model, not a general
impossibility theorem for all alternative placement invariants.

A possible future original contribution must identify the exact difference
from the nearest known mechanism, state its assumptions, establish an invariant
or bound that depends on that difference, and survive an appropriate control.
A benchmark win from an encoding, hash choice, concurrency omission or broader
bucket is not sufficient to establish such a contribution.

## Remaining concrete actions

1. Authors finish R2–R5 and explicitly scope R6; reviewer inspects those changes
   and records final source fingerprints before accepting timed data.
2. Preserve the actual test/build outputs, official Rust 1.100.0 identity,
   source/binary hashes and host limitations with the frozen checkpoint.
3. Run the proposed tiers separately with no concurrent builds or benchmarks;
   validate coverage/oracles before any performance summary is accepted.
4. Review measured evidence, failure cases and novelty claims independently
   after measurement. Keep the research stage open until those conclusions are
   supported; this pre-measurement review is not that final conclusion.

## Follow-up: corrections reviewed before measurement

At `2026-11-28T17:29:07Z`, the reviewer read the changed source and accepted the
following dispositions. These supersede the pending statuses in the historical
initial findings table.

- **R1 resolved.** The seed-derived base replaces adjacent translated windows;
  hit/miss intervals remain disjoint under wrapping translation and the
  permutation. The comments correctly avoid an IID claim.
- **R2 resolved for the planned workflow.** The dictionary runner validates the
  exact header, final newline, contiguous row order, requested backend/scenario /
  seed/iterations, count oracle, final length, timing arithmetic and page
  metadata shape. The engine runner validates its fixed schema, final newline,
  unique in-range job identity and successful/invariant status. Invalid input is
  rejected without silently discarding or editing existing evidence. The
  dictionary author reported temporary fixtures covering missing newline,
  truncated columns and incorrect job identity; these fixture runs were not
  independently repeated here.
- **R3 resolved.** The summary reads manifests, checks compatible binary,
  source, compiler, CPU, iteration/warmup/order settings and semantic/space
  definitions, requires complete runs, rejects duplicate seed/repeat trials,
  and checks equal seed/repeat coverage among compared backends. It preserves a
  configuration identifier in its output. Differing configurations must be
  summarized separately.
- **R4 resolved by source inspection.** Each engine trial creates an owned
  process session. The exception path sends TERM to its process group, waits
  briefly and sends KILL to the group even if the parent has already exited.
  This addresses descendants surviving a parent timeout. Root reported its
  cleanup check left no owned orphan; this reviewer did not launch another
  server to duplicate that check.
- **R5 resolved with an artifact condition.** The dictionary runner fingerprints
  its own scripts, research source and production path dependency, checks source
  and binary before/after each trial, and requires matching source, binary,
  compiler and arguments on resume. The engine runner fingerprints its own
  script and baseline source as well as the benchmark/server executables,
  checks unchanged inputs before jobs, compares compiler identity on resume,
  and checks Rust 1.100.0 both in the manifest and in the benchmark's embedded
  compiler report. A recorded compiler command is still not a substitute for
  the actual build log; retain that log with the frozen artifacts.
- **R6 resolved by scope.** `initial_reserved_bytes` is recorded before
  population, and the manifest calls growth post-construction insertion and
  resizing. Construction remains outside timing by design. The initial space
  floor must remain visible when interpreting that scenario.

The page implementation also now reads the removed value before clearing its
slot, making the intended storage-trait order explicit. The added certificate
test covers zero/maximal 56-bit residues, both origins, cleared occupancy and
reuse in both encodings. The author reports the full 14 library tests plus one
binary contract test, strict Clippy and release build passing with Rust 1.100.0.
These remain reported executions, distinct from this reviewer's source audit.

Final reviewed source fingerprints for this follow-up:

| File | SHA-256 |
|---|---|
| `src/lib.rs` | `7ce78fee80af3588708041c94c0eaa1206b4efb4e99b5b2c9ba8934334575ff3` |
| `src/pages.rs` | `0495c4c48b9f064c7205394774d0da3fbbd3f03ce731058f53309d235d244f82` |
| `src/rank.rs` | `00df5d8e1c6466dab227813416269dc77c5b4c1969b79f97f0808c0a617cfc28` |
| `src/main.rs` | `d59b506ad12073d2555618263995a30428ed840b1814e640c651d673f0386d19` |
| `scripts/run.py` | `c2487d88a9ee52bda8ae0d7eb0628344684e69fcc8177f7503479e6775e5b636` |
| `scripts/summarize.py` | `eb7307753316c7d480c00ad4fed18efd9a1598faf4ae876b338d860634a37ef0` |
| `scripts/engine_controls.py` | `24c7b67a3b7a0a88f209530ae5dba18afa50dceef966f252e22ae7cd25bccf84` |

The pending post-measurement gate is evidence review, not another request for
permission to run the already authorized experiments.

## Independent review of the restricted origin/movement bound

The root agent proposed the argument in `ORIGIN_MOVEMENT.md`; another agent
developed the proof and verifier. This reviewer authored neither. Directly read
both the proof and `scripts/verify_origin_movement.py`, then independently ran
the small verifier once. No proof gap was found in the stated restricted model.

The decisive reduction is valid: after deleting every other record, canonical
erasure and no survivor movement leave a singleton whose complete physical
state is determined by its fixed slot, unchanged residue and chosen constant
payload. With no retained auxiliary origin state, the same singleton cannot
decode as two different exact keys. The record's slot in every reachable
multi-record state must therefore belong to its origin's singleton-allowed
set. Contextual decoding from other live records cannot avoid the required
deletion continuation.

The proof correctly handles partially assigned slot sets. It does **not** count
arbitrary disjoint pairs as only `2^m`: it first completes them to nonempty
binary partitions by assigning unused slots to side zero. This enlarges the
allowed sets, so a contradiction within the enlarged smaller side remains a
contradiction for the original allowed sets. There are `2^m - 2` labeled
nontrivial partitions. For `r = floor(m/2) + 1`, the strict condition
`U > (r-1)(2^m-2)` guarantees `r` residues with one partition; choosing its
smaller home forces `r` records into at most `r-1` slots. The static split
achieves the claimed worst-case capacity under arbitrary insertion/deletion
histories. The universe threshold is sufficient, not claimed optimal.

The one-movement construction preserves a packed prefix/suffix by swapping the
appropriate run boundary record into a deletion hole. Insertion moves no
existing record and deletion moves at most one. Its explicit-origin upper bound
assumes occupancy or total count is separately available and charged, as the
note says. The proof does not establish a positive lower bound for the
one-movement case or an exact optimum for either parameter.

Independent executable observations:

| Slots `m` | Partial pairs checked | Completed partitions | Sufficient `U` | Guaranteed capacity bound | Two-run transitions checked |
|---|---:|---:|---:|---:|---:|
| 2 | 2 | 2 | 3 | 1 | 14 |
| 4 | 50 | 14 | 29 | 2 | 60 |
| 8 | 6,050 | 254 | 1,017 | 4 | 312 |

The program enumerates the finite partial-set combinatorics and representative
two-run states for every home-count distribution, checking every occupied
position's deletion and each possible home insertion. It does not enumerate
all dictionary algorithms or mechanically prove the singleton reduction. Its
description makes this distinction correctly.

Reviewed mathematical artifact SHA-256 values:

- `ORIGIN_MOVEMENT.md`:
  `165847cf8a5c3182ed1e9b793ccf8d91d19931bad4dda8282fce3e4d47439583`.
- `scripts/verify_origin_movement.py`:
  `26f778df7c3b57bd0069a07f7abfda83374f4e22af53adc18327a0f6bf4f0291`.

One wording clarification was requested: the connection to H1 concerns its
**primary page pair**. The complete prototype has an overflow table and hence
is not confined to this fixed-slot region. This is a scope clarification, not
a gap in the lemma. The result is meaningful evidence for rejecting this
particular metadata-free, movement-free route; its originality relative to the
broader literature is unestablished. It proves neither an engine performance
limit nor impossibility for unrestricted dictionaries.
