# Finite information/movement results

The four-slot, three-residue strict model has a finite separation: **zero
existing-record moves cannot guarantee full capacity; one move suffices**.
The negative side has a direct last-hole proof. The positive side has the
reviewed K4 case proof and an exactly checked closed set of 151 layouts. This
is a result about six possible logical keys with opaque native values. It
does not establish a general dictionary algorithm or literature novelty.

Sources and commands were pushed before execution at
`58cb0d329141f4bd25780f9cb29ef6a306de0924`. No hardware benchmark overlapped
these computations. Python was 3.12.14, SciPy 1.17.0 and NumPy 2.3.5. Each MILP
case used one HiGHS thread and one predeclared 30-second search budget; there
were no retries to seek a favorable result. All compact JSON is retained in
`../results/theory/`.

## Anchors and finite construction

| Slots | Residues | Maximum old-record moves | Numerical search outcome | Accepted mathematical conclusion |
|---:|---:|---:|---|---|
| 2 | 3 | 0 | Infeasible, no formal certificate | Impossible by independent static counting. |
| 2 | 3 | 1 | Infeasible, no formal certificate | Impossible by the same static count, regardless of movement. |
| 4 | 2 | 0 | Verified feasible witness: 16 states, 64 state/request pairs | Possible; fixed dedicated positions also give a direct construction. |
| 4 | 3 | 0 | Infeasible, no formal certificate | Impossible by the last-hole proof. |
| 4 | 3 | 1 | 30.023-second search reached limit without a witness | Possible by the separate K4 construction, despite the unsuccessful search. |
| 4 | 4 | 1 | 30.082-second search reached limit without a witness | Contextual-decoder feasibility remains unresolved. |

Numerical infeasibility is not used as a proof. In the negative anchor cases,
the accepted impossibility comes from the separately reviewed mathematical
argument. Conversely, a time limit does not contradict a known positive
construction. These outcomes expose the solver's limits as well as the model's.

The `m=4,u=3` model has 1,045 binary activation variables, 217 visible layouts,
5,550 closure constraints and 5,767 total constraints. The one-move matrix has
35,443 nonzeros. Its symmetry and search difficulty are not a data-structure
performance result.

## K4 evidence

The construction generator considers 473 endpoint assignments. Of these, 163
are injective; excluding 12 invalid three-edge-star orientations leaves 151
selected layouts. Counts by live population are 1, 12, 48, 60 and 30. Every
subset of at most four keys from six is represented: 57 logical key sets.

The separate keyset/position checker verified that each of 846 legal
state/request pairs has at least one allowed successor. It does not claim to
verify every possible physical successor. Surviving identities retain their
opaque values, visible states have unique decoders, and at most one surviving
record changes position in the selected transition. Both
successful and unsuccessful queries follow from the fixed endpoint decoder.
Replacement and absent deletion preserve the layout.

Because the numerical search did not discover this independently constructed feasible solution,
we additionally evaluated its selected activation variables against the
original model's successor generator. All 846 active closure rows passed;
the empty activation and decoder uniqueness passed. Inactive rows have
`A_s=0` and automatically satisfy the inequality. Thus the constructed witness
also satisfies the generated MILP constraints. This rules out a disagreement
between the construction and this encoding as an explanation of the timeout;
it does not diagnose HiGHS internals.

Evidence:

- `origin-k4-construction.json`: complete compact selected-state witness,
  generation counts and source hashes.
- `origin-m4-q2-d0.json`: the solver's small positive anchor and exact check.
- `origin-m2-q3-d0.json`, `origin-m2-q3-d1.json`,
  `origin-m4-q3-d0.json`: numerical negative statuses, explicitly without
  formal UNSAT certificates.
- `origin-m4-q3-d1.json`: retained unsuccessful 30-second search.
- `origin-m4-q4-d1.json`: the single predeclared larger-alphabet probe; search
  limit reached with no verified witness, not an infeasibility result.
- `k4-model-crosscheck.json`: exact activation/closure check against the
  original generated model.

Recheck either positive witness with `origin_solver.py --check-witness FILE`;
this mode uses only Python's standard library. Reproduce the model cross-check
from the repository root with:

```python
import json, runpy
from pathlib import Path
m = runpy.run_path('research/data-layout/theory/origin_solver.py')
w = json.loads(Path('research/data-layout/results/theory/origin-k4-construction.json').read_text())
selected = {tuple(s) for s in w['selected_states']}
assert (-1, -1, -1, -1) in selected
assert len({m['visible'](s) for s in selected}) == len(selected)
for s in selected:
    for op, key in m['requested_operations'](s, 3):
        assert selected & m['action_successors'](s, op, key, 1)
```

## Boundary and remaining discriminator

The last-hole argument works whenever `2(U-1) >= m-1`, with no old-record
relocation. Separately, a decoder that determines home from each record's
`(q,slot)` alone cannot guarantee full `m`-slot capacity when `U>=m`, even with
arbitrary relocation. For a fixed slot, choose each of `m` distinct residues'
home to exclude that slot; all records would have to fit in `m-1` positions.
This limitation is why reusing K4's three endpoint partitions is insufficient.

A contextual decoder can use the entire visible arrangement. Neither argument
rules out that more general one-move model. The one predeclared `m=4,u=4,d=1`
probe used unchanged source and reached its 30-second search limit without a
verified witness. It generated 3,393 variables, 557 visible layouts, 20,424
closure rows, 20,981 total constraints and 123,337 matrix nonzeros. These counts
and the no-decision classification were independently checked. No budget was
extended and no second search was run. The outcome does not rule out a
contextual decoder.

This finite stage is concluded at the stated evidence boundary. A
general-universe construction, formal refutation or tighter movement/state
bound remains open on #8. The next useful step is to derive stronger structural
constraints or use a proof-producing finite solver with the K4 positive anchor,
not to report a numerical timeout as a lower bound.
