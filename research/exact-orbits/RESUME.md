# Recovery entry

Issue #26 is the authoritative latest checkpoint pointer. This branch starts
from `e4743a0748e783bebbd7746edddb78c878ee7ef4` and preserves all inherited files.

## Checkpoint C4: closed families, structural proofs and final source bindings

Completed: read Issue #26, the parent's contract, R2 acceptance/runbook,
cross-track assessment/interfaces, original K4, exact finite model and S4
relaxation. Exact local compiler is Rust 1.100.0
(`0ef1bc386059596dada8fb65b50425aab2ea637a`, LLVM 23.1.5).

Accepted since C0:

- C1 `6dd3cc32d795be7cc86d7ee7e52dab4b365a2943`: complete safety certificates;
  all 163 endpoint-valid K4 states reduce to the inherited 151-state family.
  Both SAT anchors and scoped negative controls pass independent reconstruction.
- `orbits/rank-two-candidate.json`: the preserved initial result, 74 normalized states, 290 concrete states
  over four residues, 163 logical sets and 1,844 changing requests verified.
  This is a no-origin rank-equivariant family at **endpoint recourse two**.
  Some accepted endpoints swap two survivors and require three native transfers;
  this cost gap motivated the stronger accepted construction below.
- `orbits/rank-two-vacancy-candidate.json`: 79 normalized states, 273 concrete
  states, all 163 logical keysets and 1,704 changing requests. Full explicit
  successor certificate includes ordered vacancy moves and exact return sources.
  At most two direct survivor transfers, no exchange cycle. The written proof
  lifts to arbitrary ordered universes and any fixed B blocks at full 4B capacity.
  Native Rust: 8,190 complete finite requests; 80,000 product requests and
  1,831,720 value-map checks. Independent targeted review passed.
- `s4/selector-certificate.json`: finite numeric four-residue model, one charged
  selector bit; 862 physical states reduce to 782 winning states. Independent
  full-state verification avoids forgetting the selector in a quotient.
- `SELECTOR_CAPACITY.md`: exact binary record-local selector/capacity tradeoff
  S_min=ceil((c+1)/(m-c+1)); parameterized proof and one-movement realization.
  Contextual decoders are outside this lower bound.
- Adjacent one-bit decoder has complete static logical coverage but all 862
  physical states lose in eight rounds; empty rank 4. Both full-state proofs
  were independently reconstructed. Native one-bit prototype passed 18,768
  requests and 44,400 non-Clone value lifetime checks.
- Keeping the original 48-state S4 seed while allowing nonseed decoder conflicts
  leaves a nonempty overapproximate game. This test is inconclusive for exact
  seed extension and the unrestricted zero-metadata numeric model.
- `s4/ORBIT_STRUCTURE.md`: exact single-hole/no-repeat cycle set A(q,d),
  common-face criterion, analytic A(q,2)A(q,2)^-1=S4 at four slots, and the
  parameterized fixed-q support bound 2d-1. The fixed 79-row decoder's full
  fibers and exact cubic degree in six comparison bits have separate direct
  verification. `games/ORBIT_STRUCTURE_REVIEW.md` accepts the scoped proofs.
- Final core uses a shared static 316-byte table and borrowed iteration.
  The 8,190-case native checker and nine independent targeted controls were
  rerun against that exact binary, preserving behavior transcripts. The
  80,000-request product receipt remains bound to the earlier source version,
  explicitly recorded in `orbits/MANIFEST.json`.
- `orbits/ORDERED_PRODUCT.md`: a proof-only ordered composition eliminates
  linear lookup without stored routing/count fields. O(log(B+1)) exact
  queries use derived maxima; fused local plans give <=5B-3 survivor transfers.
  The dense ordered invariant itself requires Omega(B) on a new-minimum
  insertion. This does not retain the unordered product's two-global-move bound.

Undecided and next executable actions:

1. Read `REPORT.zh_CN.md`, `orbits/RANK_TWO_THEOREM.md`, and the independent
   `games/ORBIT_REVIEW.md`. Reproduce accepted evidence with `orbits/VERIFY.md`;
   no solver is needed. Re-run checks only for a concrete new correctness risk.
2. Implement the already proved ordered composition, then independently check
   fused donor/recipient plans, negative queries, repeated residues across block
   boundaries, extreme native labels and exact old-value returns. Only then use
   the unordered and ordered baselines as controls for two/three-block games
   with explicitly charged slack or routing. Avoid imposing the dense global
   order if the goal is to beat its proved Omega(B) update movement.
3. The reduced two-slice zero-bit search reported UNSAT without an independently
   checked proof. `s4/zero-results.json` has no accepted verdict. A future proof
   must be input-bound; even then it would decide only that restricted family.
4. Keep full numeric zero-metadata (4,4,1) open. Before a new search checkpoint
   its exact model, source, formula digest, budget and independent acceptance.

No claim yet: full zero-metadata numeric `(4,4,1)` feasibility, concurrent
publication, torn-image recovery, logarithmic lookup combined with constant
global movement, or engine speedup. Logarithmic lookup alone now has the
proof-only ordered baseline above.

## Pushed checkpoint history

- C0: `3c93ffa5cd32c6d6433d9155e3f4dd7ff8f9d0b0` — contract/model.
- C1: `6dd3cc32d795be7cc86d7ee7e52dab4b365a2943` — safety kernel/controls;
  first bounded rank search frozen.
- C2: `6dc523d0b304c7ac3073d05cedf472c3f60d17ab` — initial rank family,
  finite selector family, parameterized capacity theorem; stricter search frozen.
- C2a: `2c99b67bf4c0132015e86ec4df3de7ad7c7d4b3b` — independent selector
  contrast and reduced zero-bit search frozen.
- C3: `24379ead2013faa7ad7f091f16ced8786c67af15` — complete vacancy
  certificate, arbitrary fixed block product, native prototypes and reviews.
- C4 and later: exact SHA in Issue #26; this file cannot contain its own hash.
