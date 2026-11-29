# Charged separators give a closed family over arbitrary residue universes

This is a parameterized positive construction for #26. Its components are
familiar packed runs and boundary exchanges, not a worldwide originality
claim. The explicit family, merged-gap decoding proof and recourse accounting
are new deductions within this research branch. The construction is a useful
control and a route around the *full-capacity* local-decoder obstruction, not
a claim that the obstruction was false.

Evidence level: a written parameterized proof, not an independently
finite-checked implementation in this subtask. The accepted Rust prototype
and exhaustive receipts concern the stronger zero-slack rank construction
in `RANK_TWO_THEOREM.md`. This secondary control is not counted among those
executed results.

## Model and statement

Let `H>=1` be the number of possible hidden home labels, let `m>=H` be the
number of physical slots, and put `C=m-H+1`. A key is `(h,q)`, where
`0<=h<H` and `q` is any residue with exact equality. Ordering or arithmetic
on residues is unnecessary. Different homes may contain the same residue,
with unrelated opaque payloads. Each record stores only its unchanged `q`
and payload. There are no mutable home bits, counters, routing tables or
informative vacant bytes. The empty representation is canonical.

Fix an immutable pivot `k=floor(H/2)`. For occupancy `n<=C`, let `s=C-n`.
A permitted physical state has this left-to-right form:

    G0 R0 G1 R1 ... G(H-1) R(H-1) GH

Each `Rh` is an arbitrary permutation of the records whose home is `h`.
The internal gap `Gi`, `1<=i<H`, contains exactly one empty slot, plus
`s` additional empty slots if `i=k`. End gaps have length zero, except
`G0` or `GH` has length `s` if it is the pivot gap. Thus all surplus space
belongs to one fixed gap. No exact key repeats within a run. The family
contains **every** ordering inside each run; no canonical residue ordering
is imposed.

**Theorem.** This family uniquely decodes every exact key and its associated
opaque value, contains the all-empty state, and is closed under every legal
insert, delete and value replacement while `n<=C`. With the fixed middle
pivot, insertion relocates at most `ceil(H/2)-1` surviving records, deletion
at most `ceil(H/2)`, and replacement none. For `H=1`, interpret the insertion
bound as zero. The bounds are independent of `m`, residue-universe size,
physical run lengths and request history.

The `H-1` reserved empty slots are a real capacity cost. At `H=2` this gives
capacity `m-1`, one slack slot, no explicit home state, zero insertion
relocations and at most one deletion relocation. It does **not** give full
`m`-record capacity. It extends the one-home-bit model to an arbitrary fixed
home alphabet and exposes an explicit capacity/recourse tradeoff.

## Unique decoding, including empty runs and merged gaps

First scan occupancy to obtain `n` and hence `s`. These are computed values,
not persistent fields. The lengths of all `Gi` are then fixed algorithmic
constants for this operation. Starting at the left edge, consume `G0`, then
consume the maximal occupied run `R0`, then exactly the prescribed number
of empties in `G1`, and repeat. If the next cell is empty after consuming a
gap, the next run has length zero. Consecutive physical empties therefore do
not make the logical segmentation ambiguous: gap lengths and run order fix
where each zero-length run occurs. The scan must end at `m` after `GH`.

For example, an entirely empty array has `m=H-1+s`; consuming the prescribed
gap lengths and zero-length runs gives exactly one interpretation. This
also establishes initialization. More generally, decoding never examines
payload data. A repeated residue in two runs has two different exact homes;
the value remains attached to its physical record.

Read-only exact lookup scans the decoded requested run and compares `q`.
An unsuccessful lookup is exact. No assumption is made about a uniform
distribution of keys or residues.

## The elementary gap-transport operation

Let a run occupy `[a,b)` and suppose the cell `a-1` is an empty surplus cell
on its left. Moving the run's last record at `b-1` into `a-1` (or doing
nothing when `a=b`) shifts its occupied interval left by one. The new run
is `[a-1,b-1)`, in a different permitted internal order. The cell `b-1`
becomes empty. The old mandatory separator at `b` is still empty and can
serve as the surplus cell to the next run. Exactly one record moves when
the crossed run is nonempty, regardless of its physical length.

The reverse operation shifts a run right by one by moving its first record
into the empty cell at its right edge. This transports surplus empty space
across a whole run with one record relocation. It preserves every exact
identity and payload; it is not arithmetic encoding of values.

## Insertion

Assume the requested exact key is absent and `s>=1`. If `h>=k`, use the
rightmost surplus cell in the pivot gap. Shift runs `k,...,h-1` left by one
using the elementary operation, then place the new record immediately to
the left of old `Rh`. The pivot gap shrinks by one; each crossed internal
gap retains its required single separator. No later run changes.

If `h<k`, symmetrically shift runs `k-1,...,h+1` right by one, then place
the new record immediately to the right of old `Rh`. The number of moved
survivors is at most

\[
 d_+(h)=\begin{cases}h-k,&h\ge k,\\k-h-1,&h<k.\end{cases}
\]

Its maximum for a middle pivot is `ceil(H/2)-1`. At `H=1` there is no
crossed run. Empty crossed runs need no movement and preserve the parsing
rule above.

## Deletion and replacement

For `h>=k`, erase the requested record. If it was not the first record of
`Rh`, move that first record into the erased position. The resulting run
has shifted right by one and is one record shorter. Then shift preceding
runs `h-1,...,k` right by one. The new empty space joins the pivot gap.

For `h<k`, use the last record of `Rh` instead, then shift subsequent runs
`h+1,...,k-1` left by one. The relocation count is at most `1+d_+(h)`, hence
at most `ceil(H/2)`. Deleting a boundary record omits the initial swap;
deleting the only record makes that run empty and remains decodable.

Value replacement retains the exact key, location and all gap lengths.
It can return the old native value by moving it once out of the selected
record; that is the requested value replacement, not survivor relocation.
Absent deletion, duplicate insertion, unsuccessful lookup and rejected
over-capacity insertion leave the layout unchanged and return their exact
declared result. Arbitrary-length closure follows by induction, including
every sequence of partial occupancy, full permitted occupancy and recovery
to empty.

## What is tight, and what is not

For this **fixed family**, an insertion into a run at distance `d_+(h)`
shifts every intervening run's occupied interval by one. If all intervening
runs are nonempty, each loses one occupied endpoint and gains another, so
at least one record per run must change location. Thus the insertion bound
is exact for the declared invariant. A deletion in the interior of a target
run of length at least two additionally requires one survivor of that run
to occupy the deleted slot; it attains `1+d_+(h)` when the crossed runs are
nonempty. These witnesses exist for sufficiently large `m`.

Choosing the pivot minimizes the worst distance in the path of `H` home
classes. That proves optimality among these single-pivot path families;
it is not an information-theoretic lower bound for all representations.
Changing the topology, sharing slack, encoding home labels in within-run
permutations or admitting multiple gap placements may improve the tradeoff.

## Charged costs and stage boundaries

- Persistent state: `m` ordinary occupied/empty slots, with `H-1` reserved
  empty slots, and immutable `m,H,k`. No mutable origin or count words.
- Finding and decoding: the simple implementation scans `O(m)` slots and
  keeps `O(H)` temporary run boundaries. The theorem only bounds movement,
  not search time. Temporary boundaries may later be recovered lazily.
- Movement: entire unchanged native record objects, not `O(1)` bytes for
  an arbitrary payload type. A gap transport needs one `Option::take`
  transfer and no cloning; physical distance may be large.
- Initialization: the canonical all-empty state, `O(m)` slot initialization.
  Recovery from a *valid completed snapshot* repeats the scan in `O(m)`.
  Crash midway through a movement is not a valid snapshot guarantee.
- Operations are sequential and atomic at completed boundaries. Concurrent
  readers, pointer-stable borrowed values, transactions, panic staging and
  durability require separate publication/lifetime work. No engine speedup
  or cache bound follows merely from the movement theorem.

## Next theoretical question

The physical separators are a persistent representation of home-count
compositions; their *positions*, not empty-byte contents, carry the origin
information. A rooted tree of classes might reduce the path radius from
`Theta(H)` to `O(log H)`, but a tree embedded in one array must encode its
edges and routing without silently adding a directory or ambiguous merged
holes. No such construction is claimed here. It is a precise open next
step, with the current theorem providing a complete positive control.
