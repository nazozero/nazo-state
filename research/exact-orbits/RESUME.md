# Recovery entry

Issue #26 is the authoritative latest checkpoint pointer. This branch starts
from `e4743a0748e783bebbd7746edddb78c878ee7ef4` and preserves all inherited files.

## Checkpoint C2 preparation: accepted finite families and parameterized bound

Completed: read Issue #26, the parent's contract, R2 acceptance/runbook,
cross-track assessment/interfaces, original K4, exact finite model and S4
relaxation. Exact local compiler is Rust 1.100.0
(`0ef1bc386059596dada8fb65b50425aab2ea637a`, LLVM 23.1.5).

Accepted since C0:

- C1 `6dd3cc32d795be7cc86d7ee7e52dab4b365a2943`: complete safety certificates;
  all 163 endpoint-valid K4 states reduce to the inherited 151-state family.
  Both SAT anchors and scoped negative controls pass independent reconstruction.
- `orbits/rank-two-candidate.json`: 74 normalized states, 290 concrete states
  over four residues, 163 logical sets and 1,844 changing requests verified.
  This is a no-origin rank-equivariant family at **endpoint recourse two**.
  Some accepted endpoints swap two survivors and require three native transfers;
  a separate vacancy-executable refinement is frozen before its bounded search.
- `s4/selector-certificate.json`: finite numeric four-residue model, one charged
  selector bit; 862 physical states reduce to 782 winning states. Independent
  full-state verification avoids forgetting the selector in a quotient.
- `SELECTOR_CAPACITY.md`: exact binary record-local selector/capacity tradeoff
  S_min=ceil((c+1)/(m-c+1)); parameterized proof and one-movement realization.
  Contextual decoders are outside this lower bound.
- Keeping the original 48-state S4 seed while allowing nonseed decoder conflicts
  leaves a nonempty overapproximate game. This test is inconclusive for exact
  seed extension and the unrestricted zero-metadata numeric model.

In progress / next executable actions:

1. Run the preregistered `orbits/rank_two_vacancy.py` once, with 40-second solver
   budget, then independently check any positive family. Preserve original
   endpoint-recourse evidence unchanged. A timeout is unknown.
2. Prove the Cartesian block-product lift of the rank family to arbitrary B
   blocks and arbitrary ordered residue universes; implement a safe Rust native-V
   fixed-capacity prototype with exact returns and paid linear discovery cost.
3. Independently certify a nearby statically covering selector family whose
   safety kernel is empty. Complete the finite selector Rust prototype.
4. Finish source/cost review, parameterized canonical separators and synthesis.

No claim yet: full zero-metadata numeric `(4,4,1)` feasibility, concurrent
publication, torn-image recovery, fast key location, or engine speedup.
