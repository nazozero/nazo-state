# Exact synthesis of a contextual origin decoder

## Why this is a new question step

The immutable first-round layout report left `(slots=4, residues=4, moves=1)`
undecided after one numerical MILP time limit. It also established a positive
K4 construction at three residues, while ruling out record-local decoders at
four residues. A contextual decoder can read the whole visible arrangement;
that different model is still open. A timeout cannot settle it.

We retain the precise model and recast it as a Boolean safety/closure problem.
This permits an exact positive witness, or a replayable UNSAT proof, rather than
a numerical optimizer status. This is proof-oriented synthesis, an established
method, not a newly named storage algorithm. A newly decided finite instance
would be new evidence for this project; literature originality remains separate.

## Mathematical model

There are m physical positions, u residue symbols, and 2u exact keys `(q,h)`
with h in {0,1}. An occupied position stores q and an opaque native value;
empty positions have one canonical state. A fixed decoder must infer every h
from the entire q/empty arrangement. No mutable directory, origin bits, hidden
empty bytes, payload encoding, or retained decoder/control history is allowed.
Both homes with the same residue may coexist and have unequal values.

Insert/delete may move at most d=0 or 1 **surviving exact identities**. New-record
placement/deleted-record erasure are not charged as relocation. Queries and
replacement may leave the layout unchanged. No query-time or decoder-size bound
is asserted at this feasibility stage.

This model concerns sequential, atomic completed-operation boundaries. A
temporary empty/moved layout during execution need not be decodable, because no
other operation observes it. This does not prove concurrent visibility, borrow
stability, multi-key isolation or crash recovery.

## Exact Boolean encoding

Enumerate each concrete array s of distinct exact keys and canonical empties.
Introduce A_s meaning s is a permitted representation.

1. Require the empty array active.
2. For every two different arrays with identical visible projection, add
   `not A_s or not A_t`. This gives a single-valued exact decoder.
3. For every legal operation o at s, enumerate all one-move physical successors
   N(s,o) and add `not A_s or OR(A_t for t in N(s,o))`.

SAT is equivalent to existence of a closed representation set in this finite
model. For the forward direction choose the lexicographically first selected
successor; induction from empty handles arbitrary-length update sequences.
Conversely any valid implementation's reachable concrete representations form
a satisfying set (discard inaccessible states). Opaque payload identities are
preserved by counting positions of surviving exact keys, not residue equality.

The SAT generator enumerates moves procedurally. The positive checker separately
groups selected arrays by keyset and checks changed survivor positions. It does
not call the successor generator. For at most one relocation, these criteria
characterize an executable move: the only changed survivor cannot move into a
position retained by an unmoved survivor. A swap would count as two.

## Optional canonicalization, not required for the main encoding

If enabled, require key0's singleton at position0 and key1's singleton at position1
to be active. These keys are the two homes of the **same residue**. Other
singleton layouts remain allowed; the rule does not fix a unique singleton.
Every closed set contains at least one singleton of each key from empty, and
they cannot occupy the same position (same visible residue). A global permutation
of physical positions makes these two requirements hold. Thus this symmetry
restriction preserves feasibility. The unrestricted encoding remains available
for cross-checks; do not add unproved symmetry assumptions after a negative run.

## Preregistered finite experiments

1. Check generated state counts and independent action-vs-position equivalence.
2. Negative anchor `(2,3,0/1)` by static counting; positive `(4,2,0)` by dedicated
   positions; negative `(4,3,0)` by the first-round last-hole proof.
3. Positive `(4,3,1)` cross-check against the known finite K4 result.
4. Attempt `(4,4,1)` with the same validated encoding. Preserve the result,
   witness or proof trace, source/binary hashes, and independent checks.

An interrupted search remains undecided. A SAT claim requires the exact witness
checker; an UNSAT claim requires a closed proof ending in checked contradiction,
not merely an accepted prefix. A solver's correctness does not prove the model
matches an engine. Neither outcome establishes general-universe throughput.

## Input-binding review correction before the first search

The independent presearch audit found that native Varisat proof traces may add
new input axioms. Merely replaying a trace against a preloaded CNF and seeing an
empty clause does not bind the proof to that CNF. No search result had yet been
accepted when this was found. The checker now freezes input axioms after loading
the exact generated formula, rejects every new proof-phase AddClause and every
nonempty assumption set, and requires a checked empty consequence. Duplicate
existing clauses and checked inference steps are allowed. Regressions reject a
proof for `x AND NOT x` when the expected formula is just `x`, SAT transcripts,
and truncated traces; the legitimate contradiction is accepted. The source audit
of parser operations is retained with the independent review.

## Recovery and cost boundary

Project-owned code uses Rust 1.100.0 / Edition 2024 and forbids unsafe. Varisat is
a Rust analysis dependency, not an engine dependency; its solver/checker and
transitive crates contain unsafe internals not comprehensively audited here.
This computational certificate is not a Lean-kernel formalization. Formula/witness
format and lockfile are committed before long searches. Raw proofs are stored
only when needed for an accepted negative result; large derived enumerations
are reconstructible from fixed sources. No hardware benchmark runs overlap.

## CP6 distinct positive-certificate search protocol

The first `(4,4,1)` invocation exhausted its32MiB native-proof output limit
without a verdict (CP5). This motivates a separate `witness` mode, not a
continuation of that proof stream. The mathematical encoder and its state/action
helpers remain byte-identical to CP3; the build record includes the prefix hash.

`origin witness` disables the negative proof stream. A positive answer is accepted
only after the unchanged independent keyset/position closure checker succeeds,
with every selected state retained. Root must then run the frozen first-round
Python checker on that complete witness. A solver UNSAT reply is explicitly
`solver_reported_unsat_without_certificate_no_verdict` and is rejected by the
completed-certificate checker. Timeout, crash, or unsupported solver status also
gives no accepted verdict. Disabling proof output may change solver behavior;
no timing or bitwise-search-equivalence claim is made.

Before launch, review and freeze the mode change, source/build identity and
controls. The `witness-open` suite uses a new output directory, exports the exact
ordered DIMACS formula and records its SHA256 before the search, then permits a
single300s `(4,4,1,canonical=true)` invocation. It retains the previous32MiB
per-file child resource cap, but writes no proof file. Prior files are not read
and no manifest is overwritten. The300s budget covers the invocation after CNF
export, not an engine benchmark. No search is launched until this protocol is
pushed with the source and independent preflight review.
