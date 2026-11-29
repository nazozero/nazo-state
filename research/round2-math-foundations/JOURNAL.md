# Research journal

## CP0 — intake (2026-11-29)

- Created issue #16 and independent branch from verified baseline
  `306d40af3cbf2fa591ddc7735064078ce2000903`.
- Acquired first-round immutable checkpoint identities; no other concurrent
  round-2 candidate has been consulted.
- Started three public-source-only audits (Millennium, other math/formal proof,
  and data structures/complexity). No claims are accepted from search snippets.
- Baseline declares Edition 2024 and Rust 1.95 minimum. All work here will use
  exactly 1.100.0 without changing historical baseline code.
- Runtime initially has no Rust or Lean toolchain. Official Rust 1.100.0 manifest
  responds successfully; installation and exact version verification are next.
- No experimental results yet. Recovery instructions are in RESUME.md.

## CP1 — frozen baseline, source audits and mathematical screen

- Read first-round final reports/failures at immutable commits; deductions and
  non-repetition rules are in FIRST_ROUND.md. Inspected baseline lookup, sweep,
  declared-key transactions, durable wrapper and group publication source.
- Official Rust installed and verified: rustc 1.100.0 (`0ef1bc386`, LLVM 23.1.5),
  cargo 1.100.0. `results/environment.json` preserves exact versions and digest.
- Guest reports Xeon Platinum 8573C and CPUs 0–8. Sysfs CPU topology and cgroup
  controls are unavailable; physical exclusivity cannot be established. Formal
  performance experiments are blocked. Exact correctness/probe counts may run.
- Public evidence audits saved in sources/millennium.md and other-mathematics.md.
  These cover all seven Millennium problems and selected important 2026 results,
  actual paper/Lean source, and independent assessments. Large proof projects
  were not locally rebuilt. Scope gaps are explicit; no exhaustive literature
  completeness is claimed.
- Selected first falsifiable bridge: exact low-order deadline moments as a
  sufficient negative-expiration certificate. Known inequalities are credited;
  no originality or full-engine performance claim. Derive integer bounds and
  equal-summary adversaries before constructing a prototype.
- Next: finish data-structure source audit; prove/check moment boundaries; run
  baseline tests on exactly Rust 1.100.0. No production source changes.

## CP2 — exact theorem screen and finite proof-producing synthesis

- Added the source audit of 16 recent data-structure/allocator/complexity papers
  plus foundational and moment-filter prior art. The sunflower allocator's
  movement bound does not bound CPU construction; the paper leaves that gap open.
- Independent mathematical review accepted the classical real moment certificate
  and exact integer-balancing threshold. Parity proves no integer improvement
  for n<=8; n=9 has an explicit separating witness. This is a scoped deduction,
  not a mathematical-priority claim.
- Rust 1.100.0 / Edition2024 arithmetic audit: 24,300 sorted vectors, 107,590
  guarded cases, 11,088 accepts by each certificate, no false accepts or small-n
  disagreements. Root separately rebuilt/reran and byte-compared the JSON.
- A second independent review accepted the floor(n/3) moment-only resident-probe
  lower bound and its precise fixed-slot/endpoint-summary limitations. A strict
  extension version and the classical higher-moment extension are recorded.
- Baseline unchanged on exactly Rust1.100.0: 43 ordinary tests and 2 doctests
  passed; three ignored functions are child-process entrypoints.
- Selected the genuinely undecided finite (m=4,u=4,d=1) contextual origin model
  from frozen first-round evidence. Safe Rust SAT encoding, independent
  key-position witness checker, complete lockfile and sequential runner prepared.
- Presearch independent code review found an UNSAT trace/input binding bug before
  any search. Fixed by freezing input axioms and rejecting extra assumptions;
  specific foreign-axiom, SAT-transcript and truncation regression checks pass.
  Five meaningful encoding/checker tests and denied-warning Clippy passed after
  this fix. A routine missing-CnfFormula-clone compile attempt is retained too.
- No finite SAT experiment has run at this checkpoint. Next: finish independent
  presearch/model review, freeze final binary, then run the five declared anchors
  and the one open case sequentially. A timeout remains no decision.

## CP3 — independent presearch gates passed, search freeze

- Independent mathematical model review accepts SAT/closed-decoder equivalence,
  opaque payload lifting, multiple layouts per keyset, and the two positive
  singleton symmetry clauses. Added explicit sequential-operation boundary.
- Independent source/fixture audit reproduces the old 12-byte/16-byte input-axiom
  injection, rejects it under the guard, and accepts a real nonunit contradiction.
  Eight reviewer tests pass; 40,848 (4,4) operation neighborhoods agree with an
  independent position-distance definition. Root tests/Clippy/build pass.
- New checker accepts the immutable first-round K4 witness: 151 states and 846
  obligations. Source and release-binary digests are saved in results/origin/.
- The trusted base is explicit: project-owned glue forbids unsafe, but Varisat
  dependencies have unaudited unsafe internals. Checked finite certificates are
  computational evidence, not a claim of Lean-kernel formalization.
- Sources are frozen for sequential anchor searches, then open-case. Five anchor
  cases get 60s search budgets; the open case gets 300s. These are preregistered
  finite solver-resource budgets, not termination criteria for the research.
  Each proof file is capped at 32MiB; exceeding a budget gives no decision.
- No hardware throughput experiments are authorized by the available isolation
  evidence. The mathematical searches do not establish nanosecond performance.

## CP4 — exact anchors checked

- Executed frozen CP3 binary/source sequentially; all five finite anchors match
  their independent mathematical expectations. Complete manifests/raw results
  are in results/origin/anchors/ and anchor-crosschecks.json.
- (2,3,0), (2,3,1), (4,3,0): checked input-bound UNSAT proofs of 389, 741 and
  16,019 bytes. Each was replayed separately against the reconstructed formula.
- (4,2,0): 16 selected states, 64 closure obligations; dedicated-slot result.
- (4,3,1): solver found 128 states and 698 closure obligations. Both positive
  witnesses pass the independently coded first-round Python checker as well as
  the new Rust checker. Smaller selected-state count is not a performance result.
- Next declared action: run m4/u4/d1 open-case with unchanged code/binary and a
  300s solver budget. No unsuccessful run is to be converted into a lower bound.

## CP5 — open-case proof-output cap, no verdict

- The frozen `(4,4,1)` attempt ended with Linux SIGXFSZ (-25) after its native
  proof reached exactly32MiB, about3.846s into the300s invocation budget. It did
  not time out and did not emit a SAT/UNSAT certificate. The instance is open.
- Independent result review checked all manifest sizes/hashes, source identities
  at both commits, and formula counts by a separate projection-fiber enumeration.
  See ORIGIN_RESULT_REVIEW.md and reviews/origin/result-*.json.
- The full unfinished proof prefix is preserved losslessly as .proof.xz with
  verified byte-for-byte decompression and both hashes in archive.json. It is
  an unchecked partial stream, not an accepted negative proof. The raw manifest
  describes its original bytes; restore instructions are included.
- The source remains frozen. Next: inspect a smaller S4/three-record-face
  relaxation and preregister a distinct SAT-witness-only search if justified.
  In witness-only mode a solver UNSAT status would remain an unverified signal,
  never a theorem. No new search starts before its exact source/build checkpoint.

## CP6 — separate positive-certificate mode, prelaunch freeze

- Added `origin witness` with negative-proof output disabled. A complete SAT
  witness must still pass the unchanged independent closure checker; unsupported
  solver UNSAT has an explicit no-verdict classification rejected by `check`.
- Added ordered DIMACS export. The new `witness-open` runner records its hash
  before the search, source/model/lockfile/binary identities, and a single300s
  invocation budget in a fresh directory. Prior evidence remains immutable.
- All7649bytes of the model/enumerator/encoder source prefix match CP3 exactly.
  Five meaningful existing tests, denied-warning Clippy, and an explicit locked
  offline Rust1.100.0 release build passed. Build command, flags, compiler and
  binary hashes are recorded; this is not a hermetic/reproducible-build claim.
- Independent review and tiny positive/negative controls are stored separately.
  No open-case witness-only search has started at this checkpoint. Next command:
  `python3 research/round2-math-foundations/run_origin.py witness-open`.

## CP7 — constructive S4 / three-record-face subsystem

- Derived a16-state group-theoretic layout using four cosets of the Klein four
  subgroup of S4, and32 compatible three-record faces. Explicit formula/tables
  and a rejected restricted coset construction are in PERMUTATION_RELAXATION.md.
- The48 visible arrays decode uniquely. All64 full/face incidences support both
  deletion and reverse insertion,128 primitive transitions total, with at most
  one surviving exact record moved per primitive operation.
- Root rebuilt the standard-library-only Rust audit on1.100.0/Edition2024 with
  unsafe forbidden and reproduced the JSON byte-for-byte. A separate Python
  exact-key/slot checker validates all128 transitions and hole destinations.
- This rules out a contradiction using only this necessary subsystem. It does
  not handle duplicate residues, deletion below3records, or all insertion
  choices, and is not a full-model construction or a mathematical priority claim.
- CP6's single300s witness-only search is concurrently running with unchanged
  origin.rs/runner/binary. Inspect its manifest/process before any new search.
  The next analytical step is a precisely scoped rank-equivariant finite-to-
  arbitrary-universe bridge, with an independent review and explicit coupling.

## CP8 — original finite model remains undecided after witness budget

- The separately frozen CP6 positive-certificate search ran once for its300s
  invocation budget and was terminated without a complete witness or verdict.
  This is a wall-budget timeout, distinct from CP5's proof-output cap.
- Raw manifest/stdout/stderr/incomplete JSON are retained. The full758,102-byte
  ordered CNF is losslessly archived with raw/archive hashes and restoration
  instructions. Root checked every recorded length/hash and confirmed that
  `origin check` rejects the incomplete result. No negative conclusion follows.
- The exact `(4,4,1)` unrestricted model is still open; no blind budget increase
  or third identical search is planned. Next is the substantively stronger
  rank-equivariant question: prove its finite-to-arbitrary-universe bridge,
  independently review the quotient/embedding-lift implementation, checkpoint
  it, and only then run a separately declared finite certificate search.

## CP9 — rank-equivariant bridge, search freeze, allocator counterfamily

- Proved and independently reviewed the finite-to-arbitrary-ordered-universe
  equivalence for uniformly rank-equivariant inductive families. Legal updates
  need at mostm distinct union labels. Counts:1,053 normalized states,137 visible
  patterns,7,034 distinct all-gap operation contexts. Actual survivor identities
  are compared before normalization; the wrong order has an explicit counterexample.
- Proved layout multiplicity≥ceil(L/(2d+1)) for equal-bit runs oflengthL in
  full all-distinct-residue homewords. At m4,d1 the full layer needs≥18 layouts.
  This is a necessary condition, not an impossibility proof or one-layout rule.
- Added rank model by literal-for-literal substitution in all31,579 existing
  clauses, with explicit model/result scope and full embedding positive checks.
  Another agent reviewed exact source;13 small authorcontrols and7 tests passed.
  Root rebuilt on Rust1.100, passed tests/Clippy, matched the exact643,942-byte
  CNF hash and replayed the183-byte rank-negative anchor. No open rank solve yet.
- Next single declared invocation: run_origin.py rank-open, m4/u4/d1,300s,
  32MiB per-file limit, frozen-input proof required for any restricted UNSAT claim.
- Separately screened sunflower-inspired allocation. All495 size-countprofiles
  and554,075 bounded partitions checked. Root reproduced stdout/stderr exactly.
  A symbolic family proves fewer exact types can cost MORE representative bytes:
  for{a,a+1,a+2,a+2,(a+3)x4},a≥4, minimumR=5a+9 versus raw4a+6.
  Independent review tightened the parameter range and supplied a=3 counterexample.
  This is a partition cost metric, not an arbitrary-allocator space lowerbound.
- Park variable-size allocator integration: generic Rust V has fixed native
  representation per monomorphization; no owned variable-length arena and no
  bounded donor-replenishment/copy/remap invariant currently justify the transfer.

## CP10 — rank proof-output cap and frozen comparator semantics

- The CP9 rank-open invocation hit32MiB proof output at4.497s and exited with
  SIGXFSZ. No positive witness or checked contradiction was emitted. This is
  neither a300s timeout nor an UNSAT result. Both rank and original models remain
  undecided. Independent result review checked every recorded artifact hash and
  exact CP9 provenance; a separate checker rejects the incomplete result.
- Full unchecked proof stream and exact CNF are losslessly archived in
  results/origin/rank-open/, with raw/archive hashes and restoration guidance.
- Next distinct experiment will add only proved necessary coverage and layout-
  multiplicity clauses, after a separate equivalence/source review and freeze.
  These expose existing mathematical deductions to the solver; no budget retry
  or unsupported constraint is authorized by this failed run.
- Completed read-only comparator audit at immutable Valkey9.2.1 and Kevy7.0.0
  commits. Borrowed Kevy get_with must be used; exactTTL, abort, I/O failure and
  cross-shard crash semantics need explicit adapters/restrictions. Source-derived
  failure traces are labeled inferences, not runtime reproductions.
- COMPARATOR_SEMANTICS.md records common workloads, full adapter costs, nativeC
  toolchain requirements forValkey, and physicalCPU/storage isolation gates. No
  engine benchmark was run, and no generic/native API equivalence was assumed.


## CP11 — mechanically certified 145-cut equivalence and experiment freeze

- Proved logical-keyset coverage (49 clauses), homogeneous full-layout multiplicity
  (48 clauses), and its partial-layout dual (48 clauses). The latter two require
  rank coupling and m>2d+1. No unique-layout restriction is imposed.
- Every exact added clause independently passed base-only RUP; 35,161 propagation
  steps and all clause reasons are saved. A separate reviewed direct replayer
  accepted all145 persisted trails, both by an independent reviewer and by root.
  Exact prefix/delta checks bind the original31579 and augmented31724 clauses.
  This establishes equivalence only, not SAT/UNSAT. No proof-input guard changed.
- Independent source review accepted final d10e7b42...; root rebuilt on1.100,
  passed8 tests and strict Clippy, matched exact targetCNF569f3586..., and replayed
  the148-byte tiny negative certificate. Root binary is f057db68....
- All final and superseded97-cut preflight evidence is preserved in a deterministic
  tar.xz, with129 member byte hashes verified after extraction. Complete RUP
  trails, producer/replayer, old source, raw controls and logs are retained.
- New suite rank-cuts requires the exact independently certified formula before
  search; one `(4,4,1)` invocation,300s,32MiB/file, no retries. Save this checkpoint
  and issue before starting. Scope stays the uniform rank-equivariant family.
- No open four-slot cut solve has run at this checkpoint. No engine implementation
  or formal performance claim is made. Existing unrestricted/rank cap results
  stay immutable and undecided.


## CP12 — cut-run cap, independent result review and close prior art

- The one CP11 rank-cuts run terminated withSIGXFSZ at exactly32MiB proof output,
 4.1363s, before any completed certificate report. It did not reach the300s wall
  budget. Independent audit matched all source/build/formula identities toCP11,
  checked all raw hashes and termination evidence. Accepted result is NO VERDICT.
- Root verified raw manifest hashes, exact lossless CNF/proof archive roundtrips,
  and rejection of the incomplete JSON. The complete unchecked proof prefix is
  preserved with SHA01710c7b... and11,819,096-byte xz archive. It is not a proof.
- Prior-art audit covers implicit dictionaries, rank-rewrite codes, cosets,
  deletion metrics, Cayley graphs and twoAugust2026 dictionary/array preprints.
  Read extent/access gaps, primary source versions and hashes are preserved.
  Full third-party papers are referenced rather than redistributed in the repo.
- General permutation metadata coding, inactive states, multiple representations
  and group constructions are established. No matching exact operation/movement
  theorem was found in the inspected sources; this is not a priority claim.
- Production gate: the four-slot question removes at mostfour modelhomebits,
  not the existing64-bit hash. A packed-bitplane, generic-key collision handling,
  decoder reads/tables, payload byte movement and publication costs are required.
- Next scientific work is structural analysis of homogeneous layers and verified
  direct-context/duplicate-clause representations. No further solve is declared;
  no blind repeat or expanded budget follows from this cap. Both models stay open.


## CP13 — homogeneous common-center obstruction and exact search diagnostics

- Classified all three two-full-layout homogeneous cores up to position symmetry:
  adjacent rank swaps(01),(12),(23). Explicit two-layout cores show the earlier
  local multiplicity bound is tight; no stronger homogeneous-only bound exists.
- Derived and independently reviewed the common-center lemma: if all homogeneous
  partials share an injective radius1center, deleting the record at its unused
  slot confines the full family tofour completions; extreme deletions eliminate
  two. Hence≥3 homogeneous full layouts force all4 opposite words toduplicate.
- Each five-word group costs≥8(middle),≥10(edge),or≥11(nonminimal). Two disjoint
  groups plus6balanced words would require≥25 if eitherhomogeneous were nonminimal.
  Therefore both must have exactly2 full layouts; edge+edge needs26 and isexcluded.
  Only middle+middle and edge+middle remain, with total lowerbounds22/24. No full
  model verdict or original-priority/performance claim follows.
- Independent safe standard-onlyRust table audits used literal slots versus
  position vectors; root rebuilt and reproduced all outputs byte forbyte. All23
  relative core cases,2,304 eligibility comparisons,1,104 common-target comparisons
  and15 nonempty star subsets retained, plus the root exploratory center audit.
- Separately verified exact direct-context clause-set equality:31,579 rank clause
  occurrences have11,827 distinct clauses; final-cut formula has11,971 distinct.
  Varisat initial input is NOT serialized as native AddClause records; measured
  propagation hashes occupy65.90% of the cut-run prefix. Syntax profiling is not
  proof verification. All diagnostic scripts/formulas/raw summaries are archived.
- The suggested compact witness-only run was not launched and is superseded by
  the new structural work. Next: collision proofs and independently proved finite
  branch normalization, with no unsupported singleton/full simultaneous fixing.


## CP14 — complete analytic rank obstruction, independently reviewed

- Excluded edge cores by a mixed-family decoder collision. Proved middle-core
  mixed partial010/101 and balanced full0110/1001 multiplicities; the full24
  permutations are exactly exhausted, forcing alternating0101/1010 uniqueness.
- The alternating layouts must be A=(s,x,t,y), B=(x,s,y,t). Their partialfamily
  P010 is forced to a middlepair. Two of the four0100 candidates are already0110,
  a third is alreadyA0101, leaving at mostone despite the established≥2 bound.
- Saved a self-contained finite theorem and representation corollary. Two agents
  independently reviewed the complete chain. One caught a missing |U|≥4 scope
  qualification; the author corrected two sentences and reviewers rebound to
  exact manuscript56029b...6522a. Finite theorem and proof steps were unchanged.
- Root rebuilt two independent safe standard-onlyRust coordinate audits and
  reproduced outputs byteforbyte. All576 full A/B pairs,576 partial pairs and
 24 candidate-set cases are retained with source/compiler/output identities.
  A negative control guards the separate multiplicity premise needed in the
  terminal argument; a two-element candidate set alone would not force both.
- Rank m4/u4/d1 is now analytically IMPOSSIBLE. This is not a solver UNSAT result,
  a Lean/kernel formalization, external academic priority acceptance or engine
  performance result. Earlier timed/capped searches keep their no-verdict status.
- Unrestricted finiteu4 remains open. Valid case-normalization work is archived
  as an unused intermediate; no case solve was needed or launched. Next save the
  independently reviewed Ramsey lift and investigate the finite-universe boundary.
