# Finite origin-state feasibility experiments

Tracker: https://github.com/nazozero/nazo-state/issues/8

This directory is separate from the frozen hardware benchmark sources and scripts. At preparation of this checkpoint, the solver has been syntax-checked but **not run**. Its purpose is a bounded finite construction/refutation experiment, not a timing benchmark or production dictionary.

Read [`../ORIGIN_MOVEMENT.md`](../ORIGIN_MOVEMENT.md) for the restricted no-movement lower bound, [`../SECOND_ROUND.md`](../SECOND_ROUND.md) for the general one-movement question, and [`FINITE_K4.md`](FINITE_K4.md) for proposed human-readable finite-case arguments to cross-review independently.

## Exact model

There are `m` fixed physical slots and `u` possible residues. A live exact key `(home,q)`, with `home` in `{0,1}`, owns one record containing unchanged residue and opaque native payload. Visible storage contains only residues and canonical empty slots. There is no runtime origin field, mutable directory, tombstone, changing decoder seed, hidden empty-byte state, or payload-encoded metadata.

The solver labels keys by `2*q+home`, and uses `-1` for empty. Home labels belong to the solver/witness, **not** the hypothetical stored representation. A fixed decoder must recover home from the residue/empty array; identical visible layouts cannot have different decoders in different histories.

Each update may relocate at most `d` existing surviving records; this implementation supports `d=0` and `d=1`. New-record placement and erasure of a deleted record do not count. Swapping two existing records counts as two relocations. Queries are exact and read-only; CPU/probe work is unbounded in this feasibility model.

Both homes of the same residue may coexist with unequal opaque values. Every transition must preserve each survivor's exact key identity, not just the key set or residue multiset. Otherwise a model could silently exchange their payload ownership by relabeling unmoved slots.

## Binary feasibility constraints

Enumerate all arrays of distinct exact keys with up to `m` occupied slots. Give each concrete array `s` a binary activation variable `A_s`. Its visible projection removes the home bits from keys.

For every group `G` sharing a visible projection, require `sum(A_s for s in G) <= 1`. This establishes decoder consistency. Fix the empty array active.

For every concrete state and each legal requested insertion/deletion, enumerate all permitted physical successors `N(s,op)`, and require:

`A_s <= sum(A_t for t in N(s,op))`.

This encodes a closed valid-state set: from every active state, every permitted user operation has an active successor. Starting from empty, arbitrary valid operation sequences stay inside the selected set.

Insertion enumerates direct placement into any hole, or one existing-record movement into any hole followed by placement of the new record into **any** hole then available. Deletion erases the requested record, then optionally moves one survivor into **any** now-empty slot, including a pre-existing hole. Restricting destinations only to the just-deleted hole would change the model and could produce a false negative.

Absent deletion and existing-key replacement can preserve the layout. Queries use the fixed decoder without mutation. The objective is zero: feasibility only, not minimizing states or execution cost.

## Independent exact witness checker

`verify_witness()` does not call the MILP, its constraint builder, or its successor generator. It independently checks exact-key domains and uniqueness, the empty state, unique visible decoders, and every operation's closure. It groups selected states by logical key set, then compares the positions of all surviving exact key identities in candidate successors.

For `d<=1`, a correct resulting key set plus at most `d` changed survivor positions characterizes a permitted action: a moved record can only enter an old hole or the just-deleted position, since other survivors remain fixed. This separate method checks the action enumerator and preserves opaque payload associations even for equal residues.

A lexicographically first valid successor defines a deterministic policy. Only selected states need be saved; the policy is reconstructible. The checker is independently coded inside the same file, not a proof assistant. Its logic and model still need source review.

## State counts and expected scale

The exact concrete-state count is `sum(C(m,n)*P(2u,n))` over `n=0..min(m,2u)`, where `P(k,n)=k!/(k-n)!`. Visible layouts have at most two copies of each residue. A nonfull concrete state has `2u` nontrivial closure rows; a full state has `m` deletion rows.

| Model | Binary variables | Visible patterns | Closure rows | Total rows |
|---|---:|---:|---:|---:|
| `m=2,u=3` | 43 | 16 | 138 | 154 |
| `m=4,u=2` | 209 | 63 | 836 | 899 |
| `m=4,u=3` | 1,045 | 217 | 5,550 | 5,767 |

These are combinatorial predictions before running the solver, not measured output. Runtime output must confirm actual generated counts. The movement bound changes successor sets and nonzeros, not these counts.

With `n` existing records and `e=m-n` holes, one-movement insertion has at most `e+n*e*e` candidate actions; deletion has at most `1+(n-1)*(e+1)`. At `m=4`, these maxima are 12 and 5 respectively. Deduplication may reduce them. Therefore `m=4,u=3,d=1` is a reasonable first bounded case: roughly one thousand binary variables and thousands of sparse rows. This does not predict branch-and-bound time; it may still hit its limit.

The checker scans selected successor layouts grouped by key set. It is practical at this scale, but neither generation nor search has a general polynomial bound as the alphabet or slot count grows. Do not start a larger eight-slot case during hardware measurement.

## Checkpoint and bounded commands

Commit the source and model notes before solving. Run cases sequentially after the hardware phase. Each completed command writes compact recoverable JSON, including selected states only when a witness passes exact verification.

```sh
python3 research/data-layout/theory/origin_solver.py \
  --slots 2 --residues 3 --moves 0 --time-limit 30 \
  --output research/data-layout/work/origin-m2-q3-d0.json

python3 research/data-layout/theory/origin_solver.py \
  --slots 2 --residues 3 --moves 1 --time-limit 30 \
  --output research/data-layout/work/origin-m2-q3-d1.json

python3 research/data-layout/theory/origin_solver.py \
  --slots 4 --residues 2 --moves 0 --time-limit 30 \
  --output research/data-layout/work/origin-m4-q2-d0.json

python3 research/data-layout/theory/origin_solver.py \
  --slots 4 --residues 3 --moves 0 --time-limit 30 \
  --output research/data-layout/work/origin-m4-q3-d0.json

python3 research/data-layout/theory/origin_solver.py \
  --slots 4 --residues 3 --moves 1 --time-limit 30 \
  --output research/data-layout/work/origin-m4-q3-d1.json
```

The solver limit applies to HiGHS search, not process startup, matrix construction, verification or output. Construction/search durations are reported separately; total command duration is not promised to be at most 30 seconds. The solver uses presolve, zero relative MIP gap and one HiGHS thread. SciPy may warn that `threads` is forwarded as an unrecognized SciPy option; actual options are retained in the result. The prepared runtime is Python 3.12.14, SciPy 1.17.0 and NumPy 2.3.5. The standard-library witness checker and K4 construction need neither SciPy nor NumPy.

Anchor interpretations:

- Two-slot cases are negative by static counting: two distinct residues have only `2!` full arrangements for four home assignments, regardless of movement.
- `m=4,u=2,d=0` is positive by dedicating one slot to each of four exact keys.
- `m=4,u=3,d=0` is negative by the unique-hole argument in `FINITE_K4.md`; this is independent of numerical solving.
- `m=4,u=3,d=1` has a proposed explicit K4 construction in that note. The MILP and independent checker provide a separate finite-model cross-check, not authority to skip proof review.

Recheck a positive saved witness without importing SciPy:

```sh
python3 research/data-layout/theory/origin_solver.py \
  --check-witness research/data-layout/work/origin-m4-q3-d1.json
```

A timeout or interruption is not a feasibility decision. Preserve its status, the checkpoint, completed case files and next exact command. Save only essential summaries and witnesses, not bulk state enumerations or solver logs.

If the anchors and K4 witness agree with the reviewed proofs, make one further predeclared 30-second probe at `m=4,u=4,d=1`. Its 3,393 concrete variables allow a contextual decoder beyond the local-decoder impossibility in `FINITE_K4.md`. Do not repeatedly increase the time budget to seek a favorable result. A verified witness would show finite contextual feasibility; a timeout leaves that question open, and numerical infeasibility still lacks a formal certificate.

```sh
python3 research/data-layout/theory/origin_solver.py \
  --slots 4 --residues 4 --moves 1 --time-limit 30 \
  --output research/data-layout/work/origin-m4-q4-d1.json
```

## Evidence limits and provenance

Output includes exact source SHA-256, Python and SciPy versions, backend name, options, actual state/constraint/nonzero counts, construction/search times, solver status and independent verification. It does not currently report a separate HiGHS version; SciPy version identifies the supplying installation. Preserve that distinction.

A verified witness proves a construction only for its finite alphabet and strict model, even if HiGHS stopped at a limit after producing it. It does not establish an unbounded-universe construction, compact decoder, CPU/cache advantage or novelty. Fixed decoder tables may be large, and their practical cost is not hidden by this existence experiment.

Numerical infeasibility is labeled **numerical infeasibility without a formal certificate**. It is not an independently checkable UNSAT proof. A genuine finite UNSAT proof would exclude the same model on larger alphabets by restriction, but that inference must not be made from numerical status alone. Direct mathematical obstructions or formal certificates are required.
