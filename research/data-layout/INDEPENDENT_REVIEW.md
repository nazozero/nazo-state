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

## Post-measurement review: first matrix

Review time: `2026-11-28T17:49:47Z`. Root saved the completed first matrix at
commit `76dc1beab9421c6d057cd06e7074105c8966988a`. Its manifest identifies the
measurement source freeze as `4282ab1429a7881bde9cec80fc1c1e56ab9e3963` and binary
SHA-256 `7d73f6037da3c41c23117a5b77c2015e484136c9f586b57d4e8423deddacfb9a`.
The source hashes for the reviewed implementations and scripts match the
pre-measurement fingerprints above. The targeted read confirmation was still
running when this review was written; this reviewer read its predeclared
manifest, not its partial results. The separate engine matrix was still pending.

**Disposition:** accept the first matrix as a complete, internally consistent
record of this configured screen. Accept its descriptive arithmetic and its
reported tradeoffs. Do not yet accept a stable hardware speedup, an asymptotic
improvement, an original data structure or an equivalent-feature engine win.

### Independent numerical verification

Using a separate lightweight CSV audit, without importing the authors' row
validator or summarizer, the reviewer reconstructed the requested Cartesian
product and randomized job order and checked:

- All **1,200** rows appear exactly once in the expected order: ten backends,
  six scenarios, four sizes and five seeds, with one repeat.
- Every row has the requested identity, iteration/warmup counts, CPU, final
  length, one/two API-operation denominator and expected presence/absence
  counts. The checksum equals its recorded oracle. All ten backends agree on
  the same signature for each of the **120** common workload contracts.
- Every displayed `ns_per_op` agrees with `elapsed_ns / operations` within its
  six-decimal output precision.
- All **240** summary cells have five seeds and five trials. Their timing
  median, minimum and maximum, initial/final reserved-space medians and page
  metadata medians reproduce exactly from the raw rows.
- In all **240** matched packed/word representation pairs, reserved bytes,
  overflow count, borrowed count and primary-slot count are identical. This
  supports the stated equal-space encoding ablation; it does not isolate a
  particular instruction or SIMD effect.
- At the two large sizes, same-key churn preserves the fresh-fill reserved
  bytes and placement counters for every seed in the six dictionary layouts
  with comparable counters. Rotation has different consequences, below.

The CSV contains aggregate oracles and final lengths, not a trace of all values.
The assertion that final present/absent payload checks passed relies on the
reviewed executable checking them before emitting its row and on the runner
accepting only successful exit. This audit did not regenerate millions of keys
or rerun any timed operation while the confirmation experiment was active.

Audited artifacts:

| Artifact | SHA-256 |
|---|---|
| `results/dictionary.csv` | `108117779e2a74bb09ec06517fe4c55885e0c839cbae4340e0b921aadae125da` |
| `results/dictionary-summary.csv` | `37c6145d3e5ba2d789c7270f43e0bbcc7a01f390dfdeae084ad6dea0ef29ca30` |
| `results/dictionary.csv.manifest.json` | `e7074c9bdd27e07c25187077c0543f4b17eaeb1fd2d99b5768ae3218c36eb435` |
| `results/dictionary-summary.csv.manifest.json` | `5671031bcc0ef3aae0b4909a0472a9c7acdb3f04306f9a3500207f5a2bf94810` |

The summary configuration identifier is `7adcb616ba793f5d`.

### Space claims require both loads and operation histories

The following independently recomputed medians use requested container storage,
with the exclusions already documented. The page layouts' nominal loads are
0.75 at 786,432 keys and 0.50 at 1,048,576 keys; these are not the rank layout's
own occupancy parameter.

| Keys | History | Hashbrown bytes | Word bytes | Word-paired bytes | Rank bytes |
|---:|---|---:|---:|---:|---:|
| 786,432 | Fresh fill / same-key churn | 17,825,840 | 19,005,520 | 17,891,408 | 21,222,944 |
| 786,432 | Four complete rotation passes | 35,651,632 | 25,690,192 | 21,233,744 | 23,771,936 |
| 1,048,576 | Fresh fill / same-key churn | 35,651,632 | 34,668,624 | 33,833,040 | 29,676,320 |
| 1,048,576 | Four complete rotation passes | 35,651,632 | 38,010,960 | 34,668,624 | 37,532,704 |

Rank uses **19.06% more** than hashbrown at the 786,432-key fresh-fill setting,
but **16.76% less** at the 1,048,576-key fresh-fill setting. After rotation at
1,048,576 keys it instead uses **5.28% more**. These reversals reject a general
claim that the current rank representation is more space-efficient. They are
consistent with capacity rounding and retained per-page vector allocations;
this matrix alone does not decompose the individual causes quantitatively.

The rotation iteration count is exactly `4*n` at both large sizes. Therefore
the final logical key/value map is the **original** map, after four complete
alternations with disjoint twins. Increased overflow and reserved capacity
cannot be explained merely by ending with a different sampled key set. They
demonstrate a cost of update history for the implemented policies.

Median overflow changes as follows:

| Keys | Unpaired, fresh → rotated | Paired, fresh → rotated |
|---:|---:|---:|
| 786,432 | 83,890 → 163,675 | 41,088 → 96,320 |
| 1,048,576 | 39,387 → 101,217 | 8,827 → 32,198 |

The observed hashbrown allocation at 786,432 keys changes from 17,825,840 to
35,651,632 bytes for every seed. Under its reviewed `17*C + 48` total-byte
formula these values imply a bucket-count change from 1,048,576 to 2,097,152.
The data establish the capacity change; they do not contain a trace of the
exact insertion that triggered it. At that setting the rotated word-paired
layout uses 40.44% fewer reserved bytes than hashbrown but takes 54.450 versus
45.529 median ns/API call. This is a measured tradeoff, not dominance.

### Read lead and its uncertainty

At 1,048,576 keys, the first-matrix dependent-hit medians reproduce as
127.401346 ns for hashbrown, 82.556133 ns for word and 79.757031 ns for
word-paired. Their full five-trial ranges are respectively 106.801760–433.657626,
79.490684–89.902287 and 77.629768–375.558063 ns. Word is faster than hashbrown
in all five seed-matched aggregates; word-paired is faster in four of five.
Those matches share the dataset seed, not measurement time or independently
controlled machine conditions. Neither ratio of medians nor the matched ratios
should be represented as a confidence interval or request-tail statistic.

The independent-hit comparison points the other way at that size: medians are
23.169976 ns for hashbrown, 32.695848 ns for word and 40.478882 ns for
word-paired. The current evidence supports investigating a specific dependent
access effect while rejecting a claim of broad measured superiority. It does
not identify whether the large trial outliers come from scheduling, frequency,
shared resources, allocator placement or another cause; those causes are not
recorded by this aggregate dataset.

Before reading confirmation results, the reviewer sets these acceptance rules:

1. Require all 60 predeclared trials and their per-row validations. Retain every
   trial, including slow ones; no outlier removal or parameter retuning based
   on which backend benefits.
2. Confirm matching binary/source/compiler identities. Keep this configuration
   separate: its iteration/pass settings differ from the first matrix, so
   their rows must not be pooled into one median.
3. Report both access patterns and both sizes with all five seeds and ranges.
   Assess each size separately. A reversed or unstable effect limits the
   claim at that size; it is not grounds to erase that case or change the
   acceptance criterion. Consistent descriptive replication is useful but
   does not supply independent host-level repetitions or formal statistical
   confidence that were never collected.
4. Attribute no cache-miss or DRAM mechanism without corresponding evidence.
   At 8,388,608 keys, paired primary storage is 256 MiB and a typical overflow
   allocation puts its container near 258.125 MiB, slightly below the reported
   260 MiB LLC. The dependent loop does not stream all permanent input vectors.
   Total allocated container plus workload bytes exceeding LLC does not prove
   that every timed dependent working set exceeds it. Cache ownership and
   residency remain unknown.
5. Review the separate full-engine context on its own contracts after it runs.
   No candidate has acquired TTL, synchronization, transaction or durability
   semantics through these dictionary measurements.

The numerical table and qualified claims in the reviewed
`PRELIMINARY_RESULTS.md` are supported. The reviewer requested explicit inclusion
of the rank-space reversals and clarification of its “complete working set”
wording as above. Reviewed document SHA-256:
`8441a4cd76e3b45bb1438fad1aa09cc5e58821639f4a954fbd3b58894f4570a4`.

## Independent review of second-round parity rejection and cost model

Read `SECOND_ROUND.md` independently of its derivation author. The static
condition `P(m,n) >= 2^n` is a valid necessary condition for distinct residues
and equal opaque values, not a sufficient dynamic encoding. At full occupancy,
`m! >= 2^m` rules out the stated two/three-slot cases and leaves four/eight-slot
cases open. Repeated residues and value ownership remain additional obligations.

The parity rejection is correct. For sorted rank `i`, let the counts of lower
ranks before it, higher ranks before it and lower ranks after it be `a`, `b`
and `c`. Then `p_i=a+b`, `i=a+c`, and removing the item removes `b+c`
inversions. Its parity is therefore `(p_i+i) mod 2`, giving the stated
leave-one-out formula. Since exactly `g` positions are odd, both choices of
full permutation parity require `H_even=H_odd`. Vandermonde's identity gives
the upper bound `sum_k C(g,k)^2 = C(2g,g)`: six and seventy assignments for the
four/eight-slot cases. Assigning home one only to rank zero violates the
necessary condition, providing a valid distinct-residue counterexample.

This rejection does not settle the general `b=0,d=1` problem. The note correctly
explains why deletion-to-singleton no longer fixes the current allowed slot
when a survivor may move. Its proposed finite constraint problem preserves
per-record decoder identity, includes pre-existing holes in legal transitions
and permits multiple physical representations of one logical map. These are
necessary safeguards for any eventual synthesis/refutation. No solver result,
finite-alphabet construction, UNSAT certificate or extension to arbitrary
residues is accepted here, because none was presented. Literature originality
is unestablished.

Also read `PHYSICAL_MODEL.md`. The stated fixed-size entropy count, page and
hashbrown capacity formulas, conditional binomial/Poisson overflow calculation,
source-level primary-region count and geometric growth-allocation calculation
are consistent with the reviewed implementation. Its distinction between
allocated bytes, active timed data, hardware traffic and measured latency is
essential. The 64*n permanent workload-element count, 192*B simultaneously live
primary bytes during a doubling and 67,076,096-byte initialization extent in
the worked example are algebraically consistent. These are models and source
properties, not newly collected cache or allocation measurements. No model
correction was required by this review.

Reviewed documentation fingerprints:

- `SECOND_ROUND.md`:
  `00feff24836fb85d9ce71a288c5b0b3bfb3fed499bbfe93dc7f8e38eadd3171a`.
- `PHYSICAL_MODEL.md`:
  `e87176fda0a82458b2a27056ba8dc00066b527db4a45179111f971c772585b1c`.

## Post-measurement review: completed read confirmation

After the preceding acceptance conditions were recorded, root reported the
60-trial confirmation complete. The reviewer independently recomputed its
coverage, job order, operation/presence counts, final lengths, checksum agreement,
timing arithmetic, medians and ranges directly from its CSV. All **60 rows**,
**12 summary cells** and **20 common workload-oracle contracts** passed.
Every cell has exactly the five specified seeds. Binary, source fingerprints,
compiler identity and semantic/space definitions match the first matrix.

The iteration settings differ: 8,000,000 timed lookups at 1,048,576 keys and
16,777,216 timed lookups at 8,388,608 keys, with one full warmup pass. This
configuration has been analyzed separately; no rows were pooled with the first
matrix, no slow trial was excluded, and no implementation/build was changed.

### Aggregate timings, all five seeds retained

Units are elapsed ns/API lookup. Ranges are minimum–maximum **trial aggregates**,
not per-request percentiles or confidence intervals.

| Keys | Scenario | Backend | Median | Minimum | Maximum |
|---:|---|---|---:|---:|---:|
| 1,048,576 | hit | hashbrown | 14.789006 | 14.653046 | 16.388499 |
| 1,048,576 | hit | word | 28.411968 | 27.758065 | 30.247477 |
| 1,048,576 | hit | word-paired | 29.071984 | 28.287595 | 29.626915 |
| 1,048,576 | dependent-hit | hashbrown | 137.194272 | 118.887248 | 312.065894 |
| 1,048,576 | dependent-hit | word | 77.951568 | 76.606411 | 96.076719 |
| 1,048,576 | dependent-hit | word-paired | 81.401728 | 71.467621 | 90.033849 |
| 8,388,608 | hit | hashbrown | 35.262155 | 34.537791 | 35.822444 |
| 8,388,608 | hit | word | 50.061153 | 47.320880 | 64.423612 |
| 8,388,608 | hit | word-paired | 47.517822 | 46.659621 | 75.580832 |
| 8,388,608 | dependent-hit | hashbrown | 295.883138 | 278.778776 | 323.442412 |
| 8,388,608 | dependent-hit | word | 210.808163 | 200.135929 | 214.185312 |
| 8,388,608 | dependent-hit | word-paired | 202.504542 | 193.330674 | 206.546214 |

### Matched-seed comparison

Each entry below is `hashbrown ns/op / candidate ns/op` for that same dataset
seed. Above one favors the candidate. The final column is the median of these
five ratios, **not** the ratio of the two timing medians. Matching the seed does
not match the wall-clock time or eliminate host variation.

| Keys | Scenario | Candidate | Seed 1 | Seed 2 | Seed 3 | Seed 4 | Seed 5 | Median ratio |
|---:|---|---|---:|---:|---:|---:|---:|---:|
| 1,048,576 | hit | word | 0.503 | 0.515 | 0.590 | 0.517 | 0.521 | 0.517 |
| 1,048,576 | hit | word-paired | 0.516 | 0.518 | 0.553 | 0.514 | 0.509 | 0.516 |
| 1,048,576 | dependent-hit | word | 1.783 | 4.003 | 1.535 | 1.629 | 1.446 | 1.629 |
| 1,048,576 | dependent-hit | word-paired | 1.678 | 4.367 | 1.510 | 1.524 | 1.698 | 1.678 |
| 8,388,608 | hit | word | 0.701 | 0.686 | 0.730 | 0.556 | 0.717 | 0.701 |
| 8,388,608 | hit | word-paired | 0.737 | 0.764 | 0.457 | 0.754 | 0.747 | 0.747 |
| 8,388,608 | dependent-hit | word | 1.478 | 1.395 | 1.585 | 1.329 | 1.322 | 1.395 |
| 8,388,608 | dependent-hit | word-paired | 1.433 | 1.471 | 1.597 | 1.468 | 1.400 | 1.468 |

Both candidates beat hashbrown in **all five** matched dependent-hit trials at
**both sizes**. Both lose to hashbrown in **all five** matched independent-hit
trials at both sizes. The 1,048,576-key hashbrown dependent case still contains
a large slow trial at 312.065894 ns; the direction of every matched comparison
does not depend on excluding it. At the larger size, the dependent ratios span
1.322–1.585 for word and 1.400–1.597 for word-paired. These are observed sample
effects, not guarantees for arbitrary environments or workloads.

The confirmation supports a reproducible **configured dependent-read lead**
for these word-encoded layouts, accompanied by an independent-read regression.
The first matrix already supplies mutation and space counterexamples to a
broader win. This is sufficient to retain the narrow empirical lead for further
research without calling the mechanism original or claiming engine replacement.
It does not establish that partner borrowing is intrinsically better: the
candidate ordering changes with size and phase, and the ordinary eight-slot
control needed to isolate that attribution is still absent.

At 8,388,608 keys the observed median reserved bytes are 285,212,720 for
hashbrown, 277,348,432 for word and 270,663,760 for word-paired. The latter is
approximately 258.125 MiB, confirming the earlier warning about inferring an
LLC boundary from total allocation. No cache-residency or hardware-miss result
was obtained by this confirmation.

Audited confirmation artifacts:

- `results/read-confirmation.csv`, SHA-256
  `c30cd91399c7e7fed8abd26c5c1a6271a4033727a584beb7af66d671e4c45255`.
- `results/read-confirmation.csv.manifest.json`, SHA-256
  `41728d6701ad34f1c2003eee51acd022e8c28c844d8a337992b226be2eda378e`.

The remaining stage gate is the separately scoped full-engine reference screen
and its evidence review. No candidate production integration occurred, so even
a successful engine-control run cannot establish that these candidates beat
Nazo, Kevy Embedded or Valkey under equivalent full-engine semantics.

The subsequently published `READ_CONFIRMATION.md` was cross-checked against
these independently computed values. Its median/range table, percentage
differences, matched-seed ratio summaries and LLC limitation agree. Reviewed
SHA-256: `071914528956fda9a123a983c23a6470bc7835077b4038006323ad8b99950ed7`.

## Post-measurement review: complete engine controls

Independently audited all **108** engine records and their manifest, using only
lightweight CSV arithmetic and the previously reviewed unchanged harness. The
36 cells contain three repetitions each: three engines, six workloads and one
or four client threads. Reconstructed the product and shuffle independently;
both the manifest's job list and every CSV row match it exactly.

The fixed runner requests numeric seeds `20261129 + repeat`, giving 20261129,
20261130 and 20261131. These are seed integers, not dates. The CSV retains repeat
identifiers rather than a separate seed column, so this seed mapping is verified
through the frozen runner and requested job identity, not independently through
a returned per-row configuration field.

For every row the reviewer checked `attempted == successful > 0`, zero errors,
true invariant status, positive duration and
`ops_per_second == successful / seconds`. Compiler and reference versions agree
with the stated Rust 1.100.0 / Kevy 7.0.0 / Valkey 9.2.1 configuration. All
reported sampled quantiles are ordered and their sample counts are positive.

Additional workload checks were independently reconstructed:

- A 64-byte payload of byte `x` has inspection checksum `64+120+120=304`.
  Every read and live-TTL-read checksum equals `304 * successful` modulo 2^64;
  overwrite checksums are zero as the implementation specifies.
- Every NX row satisfies `claimed + rejected == successful` and checksum
  `304 * claimed` modulo 2^64. One-thread runs have no rejected claims. Rejected
  claims in four-thread runs remain successful decisions, not successful
  acquisitions; claim/reject counts must accompany this workload's rate.
- Every increment row has `integer_sum_after - integer_sum_before == successful`.
  Every transaction row preserves the integer total. Those are useful
  aggregate checks; conservation alone does not independently prove atomicity,
  linearizability or all failure-path behavior.

### Independently recomputed throughput

Each entry is median **million successful logical operations/second**, followed
by the minimum–maximum of three trial rates. NX counts one claim decision plus
its conditional release as the existing logical workload; a transaction counts
one requested two-key pair operation. These units must not be mixed with the
dictionary matrix's individual API-call denominator.

| Workload | Client threads | Nazo baseline | Kevy Embedded | Valkey loopback |
|---|---:|---|---|---|
| read | 1 | 5.549734 [5.172250–6.322365] | 6.072034 [3.784790–6.475555] | 0.021763 [0.015322–0.027041] |
| read | 4 | 15.024976 [10.783970–15.126636] | 18.643899 [17.958683–18.778263] | 0.060600 [0.053156–0.065278] |
| ttl_read | 1 | 4.289249 [3.937842–4.772713] | 4.587094 [3.535752–4.638686] | 0.024025 [0.019461–0.025362] |
| ttl_read | 4 | 12.900374 [12.865852–13.702181] | 13.727489 [13.470233–14.635284] | 0.051945 [0.050203–0.066634] |
| write | 1 | 5.651926 [5.317394–6.079918] | 3.976232 [3.750691–4.225707] | 0.019539 [0.017603–0.020626] |
| write | 4 | 8.630581 [8.287066–11.096155] | 5.799966 [5.452458–6.246318] | 0.050628 [0.050232–0.062365] |
| incr | 1 | 9.120920 [8.776050–9.586809] | 5.279166 [5.047961–5.555360] | 0.026969 [0.018496–0.029032] |
| incr | 4 | 9.569615 [9.114803–11.348296] | 6.701640 [6.358217–6.856053] | 0.054624 [0.054221–0.067001] |
| nx | 1 | 5.888101 [5.470950–6.834809] | 4.254260 [2.625300–4.300072] | 0.010308 [0.009326–0.013324] |
| nx | 4 | 6.025050 [5.821194–7.103989] | 6.323541 [1.959166–6.471864] | 0.025933 [0.022622–0.030911] |
| txn | 1 | 4.231236 [4.140647–4.476766] | 0.158038 [0.153706–0.161873] | 0.018503 [0.017892–0.019070] |
| txn | 4 | 5.151477 [4.580728–5.639988] | 0.064538 [0.062506–0.064972] | 0.045082 [0.041556–0.046362] |

These rates describe the fixed benchmark configuration. Kevy's selected
cross-shard pair implementation uses its `atomic_all_shards` route, whereas
Nazo's existing baseline has its own transaction implementation. The large pair
gap must be accompanied by that route description. Native `i64` versus numeric
string processing and Valkey's loopback protocol are likewise part of the
selected implementations. They are not measured improvements introduced by
the candidate layouts. No protocol cost has been subtracted from Valkey.

The screen uses 0.25-second warmup and roughly one-second measured phases.
Three trial ranges reveal variation but do not establish long-run stability or
cross-machine confidence. Closed-loop latency is sampled at approximately one
in 64 operations. Actual per-trial sample counts span **159–293,482**; a p99.9
in the smallest samples is dominated by the extreme one or few observations.
Do not call it a stable request-tail guarantee. A median of three trial p99
values is not the p99 of a merged request distribution. Resource peaks are
100-ms samples, not exact allocation peaks.

**Disposition:** accept these records as the separate, configured full-engine
reference screen. They complete the planned engine-context measurement gate.
They neither integrate a candidate nor establish candidate superiority under
equivalent full-engine semantics.

Audited artifacts and executables:

- `results/engine-controls.csv` (LF-normalized), SHA-256
  `50f62ee2d8f23fbdebdeeac05b496dd2b8b34f9d049dffc0004c80327cc1a16a`.
- `results/engine-controls.manifest.json`, SHA-256
  `59623704c6c0b7f58d27711c65a45fd154d763067cc3c05fea78aa87adcad2fd`.
- Benchmark binary SHA-256 in that manifest:
  `b70175ef02149a78c963c55931a93ef4ea09ca293932072563caaf1fc90b5fa0`.
- Valkey server SHA-256 in that manifest:
  `8cc017f08079d4561883d5e6bf5302f85e22ec420c9456dd659776a881db4937`.

## Static review of the finite MILP model and exact checker

Read the prepared `theory/origin_solver.py` and `theory/README.md` without
running MILP, importing SciPy or launching further benchmarks. The reviewer
authored neither implementation. No model-equivalence defect was identified
under the note's strict opaque-value, read-only-decoder assumptions.

A concrete state annotates each stored residue with the exact key identity
that the fixed decoder would assign to its slot. Those home labels are witness
annotations, not bits retained in the hypothetical stored record. For each
visible residue/empty array, allowing at most one active annotated state is
necessary for one fixed decoder that cannot inspect payloads or consult hidden
history. It does **not** require one physical representation per logical map;
the model allows many distinct visible arrays for the same map.

Conversely, a selected family with unique visible projections defines a decoder
on its valid observations. Fixing empty active and requiring, for every active
state and legal operation, at least one active physical successor gives a
closed family. Choosing the lexicographically first permitted successor supplies
a deterministic policy. Any correct algorithm in the stated model supplies
such a family by taking its reachable states. Extra unreachable selected states
do not invalidate a positive witness; closure from empty is sufficient. This
establishes the intended equivalence, with arbitrary fixed read-only decoder
tables and unbounded computation allowed by the model.

The physical successor generator preserves exact identities. Its insertion
cases cover direct placement and one existing record entering any old hole,
followed by insertion into any remaining hole. Deletion covers erasure and one
survivor entering any old or newly created hole. Absent deletions and replacements
need no structural transition. Requests exceeding full capacity are correctly
outside the guarantee.

The exact checker is a separate verification path: it does not invoke the MILP,
constraint builder or action-successor generator. It compares final key sets
and surviving keys' positions. For at most one moved survivor, this is
equivalent to an actual allowed transition: all other survivors stay fixed, so
the moved record's destination must have been an old hole or the deleted
record's position. The unchanged record and its payload can be transferred
there directly. Thus two equal residues cannot silently exchange opaque values.
This is algorithmic independence of checking from generation, **not** an
independently authored implementation or a proof assistant.

Numerical solver statuses remain evidentially weaker than exact witnesses.
A finite witness must pass the integer checker regardless of solver success
status. A timeout, fractional vector or numerical infeasibility is not a
formal negative result. The reviewed final revision also gives an exact
verified positive witness precedence over a contradictory numerical infeasible
status, recording the contradiction rather than hiding the witness.

Reviewed prepared artifacts:

- `theory/origin_solver.py`, SHA-256
  `15a9b99564562de789b6d41ac9d287d7342cd092950f41a7158dc20f4268f12b`.
- `theory/README.md`, SHA-256
  `b0360ba95e6475f74fda10cac8076998f6fb8e8e58cdd054edf6dd8ba2413156`.

## Independent mathematical review of the finite K4 construction

The unique-hole impossibility argument is valid. With four slots and three
residues, three exact keys can avoid both homes of a fourth key's residue.
There is one hole. With no movement or rewriting, either origin of that new
residue with the same payload produces the same complete physical state.
An exact decoder cannot represent both resulting maps. The generalized
condition `2*(U-1) >= m-1` is sufficient for this full-capacity obstruction;
it is distinct from the earlier half-capacity bound.

The K4 positive construction uses each residue's two disjoint matching edges
as the two origins' allowed slot pairs. Therefore residue plus absolute slot
determines origin independently of payload. Both origins of a residue can
coexist with different values. All movement is along the record's own edge.

The star-center invariant supplies the needed one-relocation update policy.
The reviewer checked each case independently:

- On an insertion forming a three-edge star, any center record must first move
  to its own empty leaf; the new record goes to the previously unused leaf.
  This covers the otherwise easily missed two-to-three-record transition.
- A three-edge triangle has its isolated vertex empty; every new edge reaches
  it. A star has its center empty; a leaf record can move to the center to make
  space for a new leaf-to-leaf edge.
- A three-edge path is rooted at its empty vertex. If a new edge avoids that
  root, one of its endpoints is a root neighbor. Its assigned path edge can
  move into the root, freeing that endpoint. The leaf-root case relies on the
  two non-neighbors already being joined by an existing path edge.
- Deleting from four records needs a repair only when the remainder is a star.
  The full graph was that star plus a leaf chord. Its pendant edge must occupy
  its leaf, and the remaining triangle occupies a directed cycle. The center
  record's edge reaches exactly the leaf newly freed by deleting the chord,
  so moving it there restores an empty center.

These cases cover all reachable graph types and preserve the entire surviving
opaque record. No hidden decoder state or payload reassignment is used. The
construction proves the finite `m=4,U=3,d=1` capability under the stated model;
it does not supply an arbitrary-residue algorithm.

The endpoint-enumeration generator matches the invariant and does not reuse
the MILP state/successor enumeration. Independently derived selected-state
counts are `1,12,48,60,30` by live count, totaling **151**, covering **57**
logical key subsets. There are **12** excluded bad star placements and the
exact closure checker should examine **846** operations. These were analytical
predictions at this static-review point, not executions by this reviewer.

The additional local-decoder limitation is also valid: fix a slot `v`; for
every residue, at least one origin's allowed set excludes `v`. If `U >= m`,
select that origin for each of `m` distinct residues. No local decoder of this
form can place all records in the remaining `m-1` slots, regardless of allowed
movement. This excludes a direct unrestricted extension of the K4 endpoint
rule, while leaving contextual permutation decoders outside the argument.

Reviewed mathematical note SHA-256:
`theory/FINITE_K4.md` =
`75d41f84f482d06ed2c06f91b248dab809dc17d8e8f2650ebb37b60bcd604c77`.
These arguments use established matching/two-choice mechanisms and make no
literature originality claim. Exact generated-witness results remain a separate
artifact-validation step after the checkpointed execution.

## Final artifact checks: engine report and finite witnesses

The completed `ENGINE_CONTROLS.md` and its 36-cell summary were cross-checked
against the independently audited raw rows. All **540** median/minimum/maximum
fields across throughput, sampled p99, CPU, RSS and PSS reproduced exactly.
The additional **180** sample-count and NX-derived summary fields also matched.
The report correctly labels medians of sampled trial percentiles and the
cross-workload resource envelope. Source reinspection confirmed that the Kevy
adapter chooses `atomic_all_shards` whenever its configured shard count is
greater than one; all these engine trials use 256 shards.

- `ENGINE_CONTROLS.md`, reviewed SHA-256:
  `3ec2bf5c897bd00f24aeaacf525352cc1056f7d1cc4b4e2ab0bcad5ec6ad97f4`.
- `results/engine-controls-summary.csv`, reviewed SHA-256:
  `4b2beea8b080f25f2ddc80d7792f36d6afff6f2607d24ae17ba7eef7afa6972b`.

Following source checkpoint `58cb0d329141f4bd25780f9cb29ef6a306de0924`, root
ran the finite construction and five predeclared solver anchors. This reviewer
did **not** run MILP. The reviewer inspected their JSON and independently ran
the standard-library-only witness checker on the K4 artifact and on the positive
four-slot/two-residue control.

The K4 witness passed this independent execution: **151** selected/visible
states, **846** verified updates and at most **one** surviving-record relocation.
Its analytical state counts `1,12,48,60,30`, all **57** logical key subsets,
**473** endpoint assignments, **163** injective assignments and **12** excluded
bad-star assignments agree with the generated artifact. Its generator and
checker source hashes match the actual source files. The generator's final
docstring avoids implying that this exact finite construction has already been
identified in the literature.

The two-residue control also passed an independent checker invocation: **16**
states, **64** updates and **zero** relocations. Solver state/constraint counts
for the anchor cases agree with the closed-form predictions in the reviewed
README.

| Model | Recorded solver outcome | Independently supported interpretation |
|---|---|---|
| `m=2,U=3,d=0` | Numerical infeasibility | Negative by the separate static counting proof; the numerical status is not itself a certificate. |
| `m=2,U=3,d=1` | Numerical infeasibility | The same static impossibility holds regardless of movement; again the proof is mathematical, not the status code. |
| `m=4,U=2,d=0` | Verified finite witness | Positive; the retained witness was independently rechecked and agrees with the dedicated-slot construction. |
| `m=4,U=3,d=0` | Numerical infeasibility | Negative by the independently reviewed unique-hole proof; no formal solver UNSAT certificate was supplied. |
| `m=4,U=3,d=1` | 30-second limit, no verified witness | The search failed to find a witness in budget. The separately constructed and checked K4 witness proves this finite case positive. There is no contradiction. |

Root also saved `k4-model-crosscheck.json`, reporting that the independently
constructed K4 family satisfies the original activation/closure constraints:
151 active variables, unique projections, empty active and 846 active closure
rows. Inactive closure rows are automatically satisfied when their left-hand
activation is zero. This is reported root execution; this reviewer independently
verified the witness by the different keyset/position method and reviewed why
that method is equivalent for `d<=1`.

Reviewed finite-result fingerprints:

| Artifact | SHA-256 |
|---|---|
| `theory/k4_witness.py` | `819f36e58241df5b4ebd7cd106ff5d42b95ca9b853bba7c74592c8710c534245` |
| `results/theory/origin-k4-construction.json` | `253e9cc4f28ea81be227f02ea9040f6323bfb1c56cc9a9d5bca2e05b4d2dd7e1` |
| `results/theory/k4-model-crosscheck.json` | `174c13642061f90676692c743785c945ed2cdcd4572c379ac9bd2d84f5ba80ca` |
| `results/theory/origin-m2-q3-d0.json` | `5427e5be17ab884d912e3aed5c30fd9de42fadaea30de97c8e4233d82056eeac` |
| `results/theory/origin-m2-q3-d1.json` | `6beb1a1ab33489d0ae301ef941f2183f4a07a4ce42d2765b74a99b7897fd9e1f` |
| `results/theory/origin-m4-q2-d0.json` | `56c1a2dc2778e1b77ee8985d485569b377fa8627cec8f73f8ff9754e0701bd9d` |
| `results/theory/origin-m4-q3-d0.json` | `7644573dad871898a62e0f6234d2382c0a2086bd0605b6ba34b13298e0c13feb` |
| `results/theory/origin-m4-q3-d1.json` | `3b8db96eee62757d203bbac79f131d92ca81cc85153f47b1b803d48d9f1e3abf` |

The finite separation is now supported by a human-readable proof, an explicit
finite witness, an independently executed exact checker and a different
constraint-path cross-check. These support the specified six-key construction,
not an efficient general dictionary or a literature novelty claim. The solver's
failure on a known positive instance is a concrete reason to keep all later
timeouts and uncertified negative statuses separate from mathematical results.

### Additional predeclared four-residue case

The later `m=4,U=4,d=1` record was inspected without rerunning the solver. It
reports a 30-second search limit, status 1 and `no_verified_witness`, with no
selected-state certificate. That classification is correct: the contextual
decoder case remains unresolved by this experiment.

Independent combinatorial calculation gives 3,393 concrete states, 557 visible
patterns, 20,424 closure rows and 20,981 total rows, agreeing with the artifact.
Summing the direct/one-relocation successor counts by live count also gives its
123,337 matrix nonzeros. Those checks support the generated finite instance;
they do not turn a search timeout into an impossibility proof.

The local-decoder obstruction for `U >= m` excludes the K4-style rule that
decodes each home from only its own residue and slot. This solver permits a
decoder depending on the entire visible array. Applying the local-decoder
obstruction to this more general instance would be invalid.

Reviewed artifact: `results/theory/origin-m4-q4-d1.json`, SHA-256
`627d171451921a99cb0edfe2cccc27afb877031c67edeae53d7ffcda53ca1361`.
No budget extension or additional solver run was performed by this reviewer.

## Stage review disposition

The 1,200-trial dictionary screen, separate 60-trial read confirmation and
108-trial full-engine reference screen are accepted within their documented
contracts and measurement limits. The restricted lower bounds, parity rejection
and finite K4 separation are supported by the reviewed arguments and identified
checks. The repeated dependent-read improvement is a narrow empirical result
with independent-read and mutation/space tradeoffs. It is not evidence of a
new general data structure or a full-engine replacement.

The four-residue contextual case and the unbounded-universe origin/movement
tradeoff remain open. No formal UNSAT certificate was supplied for any numerical
solver status. This completes the independent **agent** evidence review of the
current stage; it supplies no human-review claim and no authorization to merge
the research work into the production branch.

## Final provenance clarification: canonical LF files

The first-matrix audit above fingerprinted the CSV writer's original **CRLF**
bytes. The published/current first-matrix files were subsequently normalized to
**LF**. Their old audit hashes are intentionally preserved as historical
identities; they are not the hashes of the final canonical files.

The reviewer independently verified that both current files contain no CR
bytes, end in LF, and that replacing every LF with CRLF reproduces the exact
earlier SHA-256 values. Parsing both byte forms yields identical CSV records and
fields: 1,201 records including the raw header and 241 including the summary
header. This establishes a line-ending-only normalization, with no changed
measurement, ordering, cell, excluded row or recomputed statistic.

| Artifact | Final canonical LF SHA-256 | Original reviewed CRLF SHA-256 |
|---|---|---|
| `results/dictionary.csv` | `88f2a525809fa26aabfa6e2fe5ec089b40151edb642a62281e1716f57bc27d77` | `108117779e2a74bb09ec06517fe4c55885e0c839cbae4340e0b921aadae125da` |
| `results/dictionary-summary.csv` | `c0563a2e042c97eccbfea2de13e8406f28224e2ad2f4d68c66e366148ff8a9fd` | `37c6145d3e5ba2d789c7270f43e0bbcc7a01f390dfdeae084ad6dea0ef29ca30` |

The final engine report was also re-fingerprinted after its Byte-hit/overwrite
wording corrections. Its current SHA-256 is still the reviewed
`3ec2bf5c897bd00f24aeaacf525352cc1056f7d1cc4b4e2ab0bcad5ec6ad97f4`.
The current engine summary, read-confirmation report and read/engine raw hashes
continue to match the identities recorded in their respective review sections.
No earlier audit identity has been silently replaced.

## Final stage-report review

At `2026-11-28T18:13:42Z`, the reviewer read the stage `README.md`, updated
`theory/RESULTS.md` and final wording in `theory/FINITE_K4.md`. They accurately
refer to the accepted experimental and mathematical evidence. The hardware
trial classification is correct: seven exact-dictionary backends contribute
`7*6*4*5 = 840` trials; three contextual backends contribute `3*6*4*5 = 360`;
the separate confirmation contributes 60 and the unchanged-engine screen 108,
for **1,368** in total. Solver cases and witness checks are not counted as
hardware benchmark trials.

Two wording findings were corrected before this final disposition. Rank's
shift/descriptor/capacity costs are now described as included costs whose
individual timing contributions were not isolated. The 846 K4 checks are
precisely **state/request pairs, each with at least one allowed successor**,
rather than a claim to have verified every possible physical successor.

Candidate accept/reject decisions, history-dependent space findings, the
finite/unbounded and local/contextual distinctions, and both numerical timeout
classifications are consistent with this review. The documents preserve the
absence of a demonstrated original general-purpose structure or equivalent-
feature engine improvement. The unresolved questions and unimplemented repair
experiments remain future work. CI-status statements refer to root's verified
checkpoint records; this final document pass did not independently refresh
remote CI state or rerun tests, benchmarks or solvers.

**Final disposition:** accept these documents as the scoped stage conclusion
and recovery record. The broader research remains open. This remains an
independent agent review, with no human peer-review or main-branch merge claim.

| Final reviewed document | SHA-256 |
|---|---|
| `README.md` | `b0829eb8d9cfee3e1c38123f791c6e3b27307e44c2dd0d4a51a5571cde10c1a9` |
| `theory/RESULTS.md` | `37a9b3c0c2446845929247286c14123eab113c33db2c0091e0199fc3f89da032` |
| `theory/FINITE_K4.md` | `983ab8c4f4c2308335055a079106560935851ec6e9ad88aa9c3d59b5bf61275f` |
