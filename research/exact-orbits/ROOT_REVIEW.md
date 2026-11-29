# Root review of the accepted Issue #26 checkpoint

Fixed parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
All new work is confined to `research/exact-orbits/` on
`research/exact-orbits-issue26-20261129`. The latest exact commit is recorded
in Issue #26; no parent-research branch or production file is modified.

## Accepted claims and their evidence levels

| Claim | Acceptance basis | Boundary |
|---|---|---|
| Complete zero-origin four-slot dynamics with two direct survivor transfers | Full 79-row family; independently reconstructed 273-state, 1,704-edge certificate; native-value prototype | No reserved fifth slot, repeated residues retained; occupancy and native layout still consume storage |
| Arbitrary ordered residue universe | Inherited rank-lifting proof applied to the common union of before/after residues | Not an extrapolation from the finite test universe |
| Every fixed B admits full 4B capacity and at most two local survivor moves | Cartesian-product invariant and exact global duplicate checks | Current unordered implementation scans O(B); resizing and publication are outside the theorem |
| Four-slot uniform-rank threshold is exactly two | Inherited analytic one-move obstruction plus new complete positive family | No global lower bound for larger representations or unrestricted numeric decoding |
| One selector bit gives a finite one-move family | Complete physical-state safety kernel, full successor certificate, independent reconstruction and native-value checks | Four-residue universe; selector bit writes and physical bool storage charged |
| Adjacent decoder is dynamically impossible despite static full coverage | Full losing ranks and spoiling actions, independently reconstructing every allowed endpoint | Only that fixed decoder; not all one-bit or zero-bit models |
| Exact record-local selector/capacity formula | Parameterized signature/cover proof and packed-run upper construction, separate reviews and finite controls | Arbitrarily large universes, record-local decoding, d>=1; contextual decoders excluded |
| Vacancy cycles, S4 universal bridge and fixed-q support obstruction | Bidirectional parameterized proofs, cycle-type factorizations, separate mathematical review | One deletion hole, no repeated survivor movement; pair geometry is not complete closure |
| Specific decoder needs degree three in its six comparison features | Explicit cubics plus four independent parity witnesses evaluated on all 24 permutations | Fixed decoder and GF(2) feature basis only |
| Ordered block product gives logarithmic discovery without routing fields | Derived exact-key maxima, prefix occupancy predicates and fused <=5-transfer local-controller composition | Proof only; <=5B-3 update transfers and an Omega(B) lower bound for this dense ordered invariant |

“Independent” here means a separate checker or derivation within this research
team. It does not mean external peer review, proof-assistant verification or
a worldwide academic priority determination.

## Corrections that materially affected acceptance

1. The first 74-row result bounded changed identities at the endpoint. Its
   accepted transitions sometimes exchanged two survivors, requiring a temporary
   and three literal transfers. It remains a valid endpoint result, but the
   stronger movement claim was withheld until the separate 79-row vacancy-only
   family and ordered execution certificate passed.
2. Erasing the selector merges physical states. The 697/641 projection was not
   used as the final physical-state proof. Independent reconstruction uses
   all 862 physical states, 782 winners, and checks identity compatibility
   before accepting a selector change. The negative decoder likewise retains
   full physical ranks rather than only quotient counts.
3. The final zero-origin core uses a shared immutable `static` family and
   borrowed iteration. Its 8,190-case native receipt and the independent nine
   targeted cases were rebound to the final binary. The older 80,000-request
   product receipt retains its original source/binary hashes; provenance was
   not rewritten to imply that a different executable ran those sequences.
4. The selector-capacity lower bound explicitly excludes contextual decoding.
   The generic H-home upper bound distinguishes changed endpoints from the
   extra native transfers needed to execute a cyclic rearrangement.
5. The S4 bridge theorem explicitly retains the single-hole/no-repeat premise.
   Its larger-slot obstruction forbids an endpoint pair, not every possible
   closed family. The cubic-degree result similarly keeps its chosen basis.

## Unknowns remain unknown

The full zero-origin numeric `(4,4,1)` problem is open here. The fixed S4 seed
overapproximation is inconclusive. The reduced two-slice solver returned UNSAT
without an independently checked proof, so its accepted verdict remains null.
Historical timeouts, output limits and proof caps are not impossibility claims.

The prototypes establish sequential exact get/put/remove behavior with opaque
native payloads and borrowed reads. They do not establish mature engine speed,
online resizing bounds, concurrent observation, FnOnce, TTL, panic publication,
reclamation or recovery from torn intermediate images. Those later gates do
not invalidate the already proved completed-state constructions.

## Recovery and integrity

Start from `README.md`, `REPORT.zh_CN.md`, `RESUME.md` and the per-track
runbooks. The mathematical positive certificates can be checked without Z3.
The root manifest hashes the complete new artifact set and the frozen
inherited proof inputs; track manifests additionally bind executables and
receipts at their actual execution versions. No binaries or large regenerated
search spaces need to be stored in git.

No further optional timing matrix or solver run is required to accept this
checkpoint. A new search must first freeze its model, input, budget and
independent acceptance procedure, then commit a recoverable starting point.
