# Independent review of the charged-selector construction

Candidate: `../s4/selector-certificate.json`. Acceptance checker:
`check_selector_lift.py`. Receipt: `selector-verification.json`.

The independently accepted model has four slots, four residues, eight exact
keys, one persistent visible selector bit, and at most one surviving exact-key
relocation per insertion/deletion. Changing the selector is separately charged
as one bit write. The two fixed decoder slices are

```
selector 0: home-zero masks (3,5,9,3)
selector 1: home-zero masks (3,5,6,3)
```

A mask bit is one exactly at a home-zero slot; home-one slots are its complement
within four positions. A query reads the selector and checks the two allowed
slots for its exact key's residue. Unequal payloads of repeated residues remain
attached to their exact decoded keys.

## What was independently checked

The candidate constructor starts from exact-key arrays and tests local masks.
The acceptance checker instead enumerates visible `(selector,residue-array)`
words, derives every exact identity, and rejects duplicate exact keys. This
constructs exactly **862 full physical states**. Every legal membership
endpoint is reconstructed by exact logical keyset and survivor-position count,
including both possible new selector values. No candidate generator is imported.

The candidate's complete 5,184 winning membership successors and every losing
spoiling request were checked against these complete endpoint sets. A separate
Rust greatest-kernel computation produced exactly the same deletion ranks:
**782 winning states**, 64 removed in round 1 and 16 in round 2. The acceptance
checker validates Rust's complete certificate rather than trusting its counts.

Adding explicit self-loops for get, replacement, absent deletion and capacity
failure gives 18,768 winning state/request pairs. Its deterministic strategy
from selector-zero empty reaches 458 physical states and all **163** logical
keysets of size at most four from the eight-key universe. Arbitrary value
replacement and exact payload returns follow from the same parametric lifting
argument as the baseline `README.md`.

## Why the earlier 697/641 counts are a valid quotient

The search reported exact slot arrays while omitting selector multiplicity.
There are 697 such projected arrays and 641 projected winning arrays. Those
counts are not the number of complete physical states.

For a projected array `s`, let `C(s)` be its nonempty set of valid selectors.
For a membership-changing action, the possible successor arrays depend only on
the exact current array, requested key, survivor movement budget, and whether
some selector decodes the endpoint. They do not otherwise depend on the old
selector: changing one bit is always within the separately charged budget.
Every quotient endpoint therefore lifts from **every** `(c,s)`, `c in C(s)`,
to an endpoint `(c',t)` for some `c' in C(t)`. Conversely every physical edge
projects to a quotient edge. Unchanged-state requests have self-loops in both
graphs, so they impose no extra obstruction.

Induction on simultaneous deletion rounds shows that all lifts of each exact
array have the same rank and that physical winning states are exactly all lifts
of quotient winning arrays. The independent checker confirms the stronger
rank-by-rank statement for every fiber. Thus the compact quotient is sound in
this model; it would fail if selector changes had extra restrictions, selector
bits were uncharged, or intermediate writes were observable.

## A local movement obligation for selector changes

Only residue 2 changes masks, and its two masks `9` and `6` are complementary.
For each home of that residue, its allowed positions before and after a selector
flip are disjoint. Consequently **each surviving exact key of residue 2 must
change physical position whenever the selector flips**. This is a direct
disjoint-set argument, independent of the controller search.

With a one-survivor-movement budget, a flip is impossible when both homes of
residue 2 survive. If exactly one survives, that record uses the entire movement
budget; if none survives, no move is forced by this identity constraint. This
explains why changing the selector cannot silently reinterpret equal-residue
opaque values. The independent checker verifies the obligation on every chosen
physical transition and records the number of flips in each case.

This lemma is specific to the stated complementary-slice representation. It is
not a movement lower bound for arbitrary contextual encodings.

## Equal-resource static-positive, dynamic-negative control

Changing the second slice to `(3,5,9,12)` makes residue 3 the flexible residue.
This nearby model has the same four slots, four residues, one selector bit and
one-survivor-move budget. Its complete 862-state physical family statically
represents all 163 logical sets, including all 70 full sets. Nevertheless its
greatest safety kernel is empty. Independent reconstruction and the complete
negative certificate agree on physical deletion layer sizes
`80,8,40,138,176,240,120,60`.

The projected arrays number 699, with deletion layer sizes
`68,8,40,137,164,192,60,30`. Every selector lift again has the same deletion
rank. In particular, either empty representation has rank 4: from empty, the
certified adversary forces a missing successor within at most four requests.
The retained first spoiling request at selector-zero empty is insertion of
exact key 6, and the certificate accounts for **every** possible implementation
response before choosing the next adversarial request.

The independently checked negative certificate is
`../s4/selector-negative-certificate.json`; its receipt is
`selector-negative-verification.json`. It rules out this fixed two-slice
decoder, not every one-bit decoder. Together with the positive, it demonstrates
that static full coverage and resource counts alone do not determine dynamic
closure, even within this very small common construction class.

## From a finite winning family to a bounded local controller

The full successor certificate is useful evidence but need not be the runtime
controller. There are only `2 * 5^4 = 1250` visible states, including invalid
ones, so membership in the accepted winning family fits in a fixed 1,250-bit
lookup table (160 bytes in twenty `u64` words). Fixed program data are explicitly
charged; the one selector bit remains the only added mutable model state.

For insertion with `n` old records and `h=4-n` holes, procedural enumeration
considers `h` direct placements plus at most `n*h*h` choices obtained by moving
one old record to a hole and then choosing a hole for the inserted record.
For `n=0,1,2,3` the bounds are `4,12,10,4`: at most 12 array candidates,
or 24 including both selectors.
Deletion first erases its record and considers at most
`1+(n-1)*(5-n)` arrays, at most 5, or 10 including both selectors.

These enumerations are complete for the one-survivor-movement budget by the
endpoint/path argument in the baseline README. Each candidate must preserve
the exact expected identity at every survivor position **before** its winning
membership bit is accepted; checking only residues would wrongly permit
selector-based reinterpretation. An accepted endpoint exists by the full
certificate. This converts offline enumeration into a bounded finite-cell
construction without claiming that the fixed-table size scales well with
capacity or universe size.

## Recovery and remaining boundaries

Both empty selectors are winning. Initializing from selector-zero empty costs
at most four legal insertions, each with at most one survivor move and one bit
write. A saved completed-operation physical state in the winning family can be
decoded from four residues plus the selector; no free mutable controller
history is required. Recovery from arbitrary intermediate writes is unproved.

The retained candidate file contains the full physical family and controller;
the separate graph/proof can be deterministically regenerated and hash-checked,
so it is not duplicated in Git. The result changes the zero-metadata model by
adding one explicit bit and does not decide unrestricted `(4,4,1)` without that
bit. It is a finite sequential construction, not a claim of global originality,
unbounded-universe capacity, concurrent publication, or engine performance.

## Reproduce

First compile `kernel.rs` as described in the baseline README, then run:

```bash
python3 research/exact-orbits/games/check_selector_lift.py \
  /tmp/nazo-issue26-games/kernel \
  research/exact-orbits/s4/selector-certificate.json
```

The script rejects an invalid winning successor and an omitted candidate
request. The full physical graph, independent proof, candidate certificate,
projected winning family and checker source are SHA-256-bound in the receipt.
Replace the candidate filename with `selector-negative-certificate.json` to
reproduce the adjacent negative; malformed rank/spoiler controls are then
rejected instead.
