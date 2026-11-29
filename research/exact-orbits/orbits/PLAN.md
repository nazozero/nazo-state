# Orbit and separator construction plan

Task: #26. Parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Inherited mathematical inputs: #3 at `5fc11dd75f7d51daad150d85bee7c238cb87e671`,
#16 at `01e9e2854fe21bc0289307db580907ab8b51921b`.

## Frozen hypotheses

1. A middle reservoir of canonical empty cells and `H-1` mandatory empty
   separators encodes `H` home classes with no mutable origin metadata. The
   exact closed family supports every legal insertion/deletion/value update,
   arbitrary residue universes and repeated residues across homes. Capacity
   is `m-H+1`; insertion survivor movement is at most `ceil(H/2)-1`, deletion
   at most `ceil(H/2)`. The separator slack is charged, not free. Familiar
   packed runs and shared arrays are prior art; no worldwide novelty claimed.
2. Raising the four-slot no-slack rank-equivariant survivor budget from one to
   two may permit a complete closed family. The one-move negative theorem
   does not apply to the changed budget. A positive certificate must include
   repeated residues and every low-occupancy layer. A search limit gives no
   mathematical verdict.

## Acceptance and limits

For (1), give a parameterized proof plus a Rust 1.100.0 / Edition 2024
prototype moving non-Clone opaque records. A separately written finite
checker must enumerate the complete declared family and validate decoding,
exact-key/payload association, each request, and charged survivor movement.
Completed operations are sequential atomic boundaries; temporary moves,
concurrent borrowers and crashes are outside this stage.

For (2), use a 45-second Z3 budget, freeze the finite formula and solver
version, retain the complete positive family only if checked independently.
Do not retain large formulas or solver trace dumps; deterministic source and
hashes identify them. A negative solver reply without an independent proof
is unaccepted. Parent alone checkpoints/pushes before an expensive run.

## Commands and recovery

The prepared d2 model has 1,053 variables, 11,537 deduplicated clauses and
ordered DIMACS SHA-256
`8a42811486a2f1257544605faebc989634217be0fab83a62075a0051de599cba`.
Its generator is `rank_two.py`; the solver is Z3 5.4.1. After parent pushes:

```sh
timeout 45 python3 research/exact-orbits/orbits/rank_two.py \
  --timeout-ms 40000 --out research/exact-orbits/orbits/rank-two-candidate.json
```

The explicit budget counts endpoint positions of surviving exact identities.
A two-survivor exchange can require a temporary record plus three transfers;
do not describe that as two physical transfers or stable borrowed addresses.

Bound each experiment to 45 seconds. Retain compact result JSON and failed
hypotheses. No engine benchmark or other research branch is touched.

## Second, strictly stronger physical-movement hypothesis

The first search succeeded and its separate checker accepted 74 normalized
states. However, 201 of 1,844 concrete state/request pairs in that family
require exchanging two survivors. Endpoint recourse is two, but such a
cycle takes one temporary record and three transfers. This is a real cost
distinction, not a failure of the first certificate.

Preregister one separate experiment retaining the same exact states and
decoder constraints, but excluding two-survivor cycles from every allowed
edge. With at most two moved survivors, every remaining directed movement
graph is a vacancy path or independent vacancy paths; each survivor can
then transfer directly to its final empty slot once. New placement occurs
last on insert; requested deletion occurs first on delete.

Source: `rank_two_vacancy.py`. Independent checker:
`check_rank_two_vacancy.py` (it imports no search module). Preserve the first
source and certificate unchanged. After parent pushes this specification,
the strict prepared formula and both sources, execute exactly once:

```sh
timeout 45 python3 research/exact-orbits/orbits/rank_two_vacancy.py \
  --timeout-ms 40000 --out research/exact-orbits/orbits/rank-two-vacancy-candidate.json
python3 research/exact-orbits/orbits/check_rank_two_vacancy.py \
  research/exact-orbits/orbits/rank-two-vacancy-candidate.json \
  --out research/exact-orbits/orbits/rank-two-vacancy-verification.json
```

The second command is only meaningful after a positive solver response.
Any other response remains without an accepted mathematical verdict.
