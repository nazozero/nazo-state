# State layout research: stage 1 findings

**There is no demonstrated original general-purpose data structure or
equivalent-feature engine speedup from this stage.** The evidence supports a
narrow dependent-read advantage for a known quotient-page layout, rejects a
broad throughput/space advantage for the current candidates, and establishes
several scoped information/movement obstructions plus a finite constructive
separation. The broader research remains open.

The stage comprises **1,368 retained hardware trials**, safe Rust prototypes,
mathematical arguments, exact finite witnesses, failed searches, a primary-source
prior-art audit and independent agent review. Production code is unchanged.
No merge is authorized by this report.

## Research identity and evidence map

| Item | Identity / evidence |
|---|---|
| Parent Issue | [#3](https://github.com/nazozero/nazo-state/issues/3) |
| Origin information versus movement | [#8](https://github.com/nazozero/nazo-state/issues/8) |
| History-dependent space and repair | [#14](https://github.com/nazozero/nazo-state/issues/14) |
| Independent branch | `research/data-layout-20261129` |
| Fixed production baseline | `306d40af3cbf2fa591ddc7735064078ce2000903` |
| Frozen hardware-measurement source | `4282ab1429a7881bde9cec80fc1c1e56ab9e3963` |
| Frozen finite-theory source | `58cb0d329141f4bd25780f9cb29ef6a306de0924` |
| Compiler | Official Rust **1.100.0**, `0ef1bc386059596dada8fb65b50425aab2ea637a`, LLVM 23.1.5 |
| Recovery entry | [STATUS.md](STATUS.md), latest parent-Issue checkpoint, [RUNBOOK.md](RUNBOOK.md) |
| Review | [INDEPENDENT_REVIEW.md](INDEPENDENT_REVIEW.md): separate agent, not external human peer review |

First-round hypotheses were frozen before examining other parallel candidate
work. This research did not read other researchers' candidate branches, Issue
bodies or result artifacts. Public papers and upstream reference implementations
were audited separately in [PRIOR_ART.md](PRIOR_ART.md).

## 1. Exact dictionary results

The first matrix has 1,200 trials: ten implementations, six operation contracts,
four sizes and five seeded layouts. Of these, 840 are exact single-threaded
dictionary comparisons; 360 retain additional baseline/concurrent-map costs
and are explicitly contextual. A separate 60-trial longer/larger read follow-up
uses the same exact dictionary semantics and binary. A separate 108-trial screen
measures the unchanged complete engines. These tiers and configurations are
never pooled.

At **8,388,608 keys**, the confirmation gives the following median aggregate
nanoseconds per API call over five seeded layouts. Brackets are the minimum and
maximum **trial mean**, not request percentiles or confidence intervals.

| Exact layout | Independent hit | Dependent hit | Fresh reserved bytes |
|---|---:|---:|---:|
| hashbrown 0.17.2 | 35.262 [34.538, 35.822] | 295.883 [278.779, 323.442] | 285,212,720 |
| Word page | 50.061 [47.321, 64.424] | 210.808 [200.136, 214.185] | 277,348,432 |
| Word paired | 47.518 [46.660, 75.581] | 202.505 [193.331, 206.546] | 270,663,760 |

Word-paired's dependent-hit median is **31.56% lower**, while its independent-hit
median is **34.76% higher**, than hashbrown's. Both word forms beat hashbrown in
all five matched-seed dependent-hit trials, and lose in all five independent-hit
trials, at both confirmation sizes. Each next dependent key comes from the
actual previous lookup's payload. Independent hits obtain keys from an input
array and allow inter-query overlap. These workloads answer different access
questions; neither is a universal lookup performance measure.

The longer confirmation retains its outliers. The first and follow-up phases
have different iteration settings and visibly different rates, so their values
are not mixed. There are no PMU cache-miss, instruction or cycle measurements.
Total allocation exceeding the reported LLC is not sufficient evidence that
the active dependent-read set exceeds it. See
[READ_CONFIRMATION.md](READ_CONFIRMATION.md) for all sizes, individual-seed
ratios, exact timing settings and the LLC caveat.

### Mixed-operation evidence rejects a broad win

At 1,048,576 keys in the first matrix, median ns/API call was:

| Layout | Hit | Miss | Same-key churn | Rotate disjoint keys | Post-construction growth |
|---|---:|---:|---:|---:|---:|
| hashbrown | 23.170 | 8.879 | 26.459 | 27.380 | 72.423 |
| Word page | 32.696 | 14.525 | 27.287 | 55.619 | 109.590 |
| Word paired | 40.479 | 19.746 | 47.490 | 53.335 | 106.001 |
| Rank layout | 53.235 | 37.771 | 142.831 | 187.738 | 222.444 |

Churn and rotation count a remove and insert as two API calls. Growth starts
after empty-map construction; the page's initial 16-KiB allocation is outside
that timer and separately reported. It is not a resize-tail measurement.
The safe page representation eagerly initializes typed page storage, whereas
hashbrown initializes its control storage without constructing unused payloads.
Thus growth differences do not prove an inherent lower bound for quotienting.
Full results, including packed encodings and contextual controls, are in
[PRELIMINARY_RESULTS.md](PRELIMINARY_RESULTS.md) and the raw/summary CSV files.

### The same final map can retain different spatial states

Four complete rotate passes at 1,048,576 keys return to the original logical
key/value map. Nevertheless, median requested owned storage changes as follows:

| Layout | Fresh fill, bytes | Same final map after rotation, bytes |
|---|---:|---:|
| hashbrown | 35,651,632 | 35,651,632 |
| Word / packed page | 34,668,624 | 38,010,960 |
| Word / packed paired | 33,833,040 | 34,668,624 |
| Rank | 29,676,320 | 37,532,704 |

Paired overflow grows from 8,827 to 32,198 entries, unpaired overflow from 39,387
to 101,217. Rank's initial space advantage reverses. At 786,432 keys, hashbrown
itself doubles retained storage under this rotation history. Neither structure
has a universal space win. The page implementation does not promote overflow
records into deleted primary holes, and none of the candidates shrinks. Static
occupancy estimates cannot explain those histories away.

The independent follow-up [#14](https://github.com/nazozero/nazo-state/issues/14)
records a precise maintenance-cost question and discriminating workloads.

## 2. Derivation, physical accounting and candidate disposition

For an exact map of `n` keys from universe `U` with independent `b`-bit values,
a fixed-length representation needs at least

\[
\left\lceil\log_2\binom{U}{n}+bn\right\rceil
\]

bits in the worst case. At `U=2^64`, `b=64`, `n=1,048,576`, this is about
13.68034 bytes per entry. It is an information bound, not an accessible dynamic
layout. Empty capacity, origin information, allocator rounding, mutable state
and dependency depth still have to be paid for. Workload values forming a key
cycle do not themselves carry full independent-value entropy.

The page prototypes use a bijection `y=mix(key)`, logical home `y mod 2^p` and
exact residue `y>>p`. Position retains the omitted routing bits. Four values and
four exact certificates occupy one aligned 64-byte page; a borrowed slot must
retain its logical home. The word certificate `(q<<2)|2|owner` uses zero as the
empty code. This is exact quotienting, not a probabilistic fingerprint.

The equal-size packed/word comparison shows that fewer encoded bits do not
automatically make the executed representation cheaper. It measures the whole
layout/code-generation choice, including field order, not an isolated unpacking
instruction or a verified SIMD effect. Likewise, one aligned primary page is
not evidence of exactly one hardware cache miss. All allocation capacities,
overflow, initialization, shifts and old+new growth storage are charged in
[PHYSICAL_MODEL.md](PHYSICAL_MODEL.md).

| Candidate | Evidence-based disposition |
|---|---|
| H1: seven-byte exact residue pages | Reject as the preferred current representation. Same-size word encoding is materially better in several measured paths; no new algorithm was identified. |
| H1b: word certificates | Retain the scoped dependent-read lead. Independent hits, misses and multiple mutations regress against hashbrown. |
| H2: fixed partner vacancy borrowing | Retain only as a layout/capacity tradeoff. It reduces fresh overflow but adds access and maintenance costs. It is an eight-slot grouped bucket, not independent two-choice hashing or an original routing principle. |
| H3: bitmap/rank dense generic values | Correct native ownership in the tested model; reject a broad time/space improvement. Suffix shifts, descriptors and retained vector capacity are charged, but their individual timing contributions were not isolated. Worst-case update movement is linear in page population. |
| H4: unrestricted residue-only relocation | Reject the naive form: origin can become ambiguous. Stronger invariants require their own proof; the general contextual model is not ruled out. |
| Leave-one-out parity origin encoding | Reject by algebraic counterexample. At four slots it can represent at most six of sixteen distinct-residue home assignments. |

The prior-art audit covers quotienting, SwissTable/F14, rank/HAMT/CHAMP,
cuckoo/Robin-Hood/hopscotch hashing, modern succinct/open-addressed dictionaries,
PAX, ART, Masstree, static perfect hashing and allocation work. Its entries
distinguish inspected papers, inspected source and abstract-only leads. These
established mechanisms are not renamed as original results. Specialized `u64`
timings establish no arbitrary native-payload performance claim.

## 3. Mathematical outcomes

All following statements concern a strict fixed-region model: unchanged exact
residues and opaque values, canonical empties, no hidden mutable state, exact
read-only queries and a stated old-record movement budget.

1. **No origin state and no movement:** for `m=2g` slots and
   `U > g(2^(2g)-2)`, guaranteed capacity is at most `g`; a static half split
   achieves `g`. Singleton deletion fixes disjoint origin-allowed position sets;
   binary completion and pigeonhole give the obstruction. For eight slots the
   sufficient threshold is 1,017 residues. It is not claimed minimal and is not
   a lower bound on an unconstrained engine with overflow.
2. **Unique last hole:** full capacity with zero old-record movement is
   impossible when `2(U-1)>=m-1`. Inserting either home of an absent residue into
   the same sole hole gives identical visible states for different exact maps.
3. **Finite movement separation:** at four slots and three residues, zero moves
   cannot guarantee four entries, while one move can. The K4 endpoint
   construction has 151 valid layouts. All 846 state/request pairs were exactly
   checked for at least one allowed successor. This uses established matching
   ideas in a six-key universe.
4. **Local versus contextual decoding:** if home is determined by `(q,slot)`
   alone, full `m`-slot capacity is impossible when `U>=m`, even with arbitrary
   relocation. This does not rule out decoding from the whole arrangement.
5. **Four-residue contextual case:** the one 30-second numerical probe found no
   witness. Its feasibility is unresolved; no UNSAT proof was produced.

The earlier restricted bound, K4 case analysis and the model/decoder arguments
passed separate agent review. The reviewer also independently ran the exact
witness checker. Finite enumeration is not a proof-assistant formalization.
Numerical negative statuses are explicitly distinguished from mathematical
proofs, and both 30-second search failures are retained. See
[ORIGIN_MOVEMENT.md](ORIGIN_MOVEMENT.md), [theory/FINITE_K4.md](theory/FINITE_K4.md)
and [theory/RESULTS.md](theory/RESULTS.md). Literature originality remains
unestablished; these are local derivations and scoped research outcomes.

## 4. Complete-engine reference and semantic limits

The 108 unchanged-engine trials cover Nazo baseline, Kevy Embedded 7.0.0 and
Valkey 9.2.1, with read, live TTL read, overwrite, increment, NX and successful
two-key isolated operations, at one/four client threads and three repetitions.
Every operation-error count is zero; byte/NX checksums, increment totals and
transaction sum preservation were independently recomputed.

In this configured screen, Kevy's median reads exceed Nazo's, while Nazo's
overwrites, increments and successful two-key transactions are faster. NX
ordering changes with client count. Valkey includes real loopback protocol
and transport with pipeline one; this is not its server capacity ceiling.
Kevy's selected transaction adapter uses `atomic_all_shards`, an important
implementation difference. Short sampled P99 values are not robust
long-duration tail estimates. [ENGINE_CONTROLS.md](ENGINE_CONTROLS.md) preserves
all rates, ranges, resource envelopes and these contract distinctions.

No new candidate has TTL, concurrent reclamation, multi-key isolation,
callback-panic staging or durable publication. None was integrated into these
engine runs. Therefore this stage **does not demonstrate superiority over
Baseline, Kevy Embedded or Valkey under equivalent full-engine semantics**.

## 5. Verification, reproducibility and next research gate

The research crate forbids unsafe code. Fourteen focused library tests and the
all-backend operation-oracle test passed; collision, deletion, resize, maximum
residues and native value ownership are covered. The dedicated Rust1.100.0 CI
runs formatting, clippy, debug/release tests and the standard-library
mathematical/witness checks. The ordinary repository CI also remains green on
the verified checkpoints. Exact final checkpoint links belong in the Issue.

Manifests retain seeds, order, operation counts, compiler/source/binary hashes,
allocation scope and environment. Every trial was written and synced before
the next one. Source freezes were pushed before long work. Only compact
per-trial aggregates and finite witnesses are stored; no binaries, dependency
trees, request traces or large solver dumps are committed. Raw CSV line endings
are canonical LF; the review records any earlier CRLF-byte identities separately.

This stage's scoped findings have sufficient evidence for an accept/reject
disposition. The overall research stays open, with these concrete next actions:

1. **#8:** derive stronger structural restrictions or use a proof-producing
   finite solver for contextual origin decoding. Keep K4 as a positive anchor;
   do not turn numerical timeouts into lower bounds or assume an unbounded
   alphabet behaves only by relative order.
2. **#14:** derive a charged repair potential and test identical final maps
   reached through different histories. Count reverse-index bits, overflow
   scans, old-record moves, retained capacity and transient resize peaks.
3. **Dependency-path lead:** add an ordinary eight-slot bucket control and a
   matched initialization-cost experiment before attributing gains to partner
   ownership or quotienting. Use a new source freeze and new manifests.
4. **Engine gate:** integrate only a candidate that survives those discriminators,
   then preserve and validate the complete baseline semantics before making an
   engine-level performance claim. Independent review remains required before
   any main-branch merge.
