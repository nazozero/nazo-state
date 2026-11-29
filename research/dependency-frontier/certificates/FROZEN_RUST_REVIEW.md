# Independent review: permanent cuts Rust prototype

Source: `frozen_cuts.rs`.
Reviewed SHA-256: `4dc81df9151f1ed8f69146db9b842b3600e97b1543341188640790fc54df276d`.
Status: static review complete, no must-fix flaw found within the stated model.
Root independently compiles Rust 1.100.0/Edition 2024 and runs the source-linked
oracle. This review does not assert physical persistence, concurrency safety,
allocator-tail bounds, or complete native engine semantics.

## Exact dependency meaning

`events` stores principal ideals, while `ColorIndex` stores cumulative natural
prefix information. Those meanings must differ for nonuniversal events. The
code preserves this distinction: parent aggregation joins `events[parent]`;
`prefix_cuts` is used only to normalize a true `Prefix(k)` certificate. The
causal-versus-chronological unit test specifically exercises this distinction.

Every aggregate is normalized at the current immutable index end before the
transition. Therefore a surviving `Prefix(k)` reaches into the unresolved tail
and dominates all finalized events; it cannot enter the one-excluded-top
branch. A `Frozen` aggregate is exact componentwise union in a permanent-color
basis. Duplicate parents are semantically harmless and explicitly charged.

## Color index and normalization

For a uniform appended interval of color c, the latest opposite-color handle
is constant. Dense `Row {color, other}` copies that fixed field; the latest
same-color handle is the queried event itself. `prefix_cuts` reconstructs the
full pair exactly. The run backend stores the identical row descriptor with
half-open interval bounds. Its binary search returns the unique containing
run; append maintains sorted adjacent intervals and never edits earlier rows
or runs. The old latest pair changes only when a nonempty interval is appended.

The Frozen membership guard rejects an event larger than both cuts before
looking up its row. Hence a valid historical certificate never reads unresolved
or future identity metadata. The empty certificate likewise performs no lookup.
Prefix membership needs only its fixed ID comparison. Normalization can safely
leave an old Prefix unconverted until a later operation needs its common basis.

## Transition branches

`latest` contains both active nontrivial-component maxima or neither; a state
with exactly one present maximum is unreachable under the initializer and
transition rules. Both omitted maxima are a real antichain-three obstruction,
so rejection occurs before mutation. Once either is included, the parent's
frontier-locality lemma excludes any hidden width-three obstruction earlier in
the poset. With no finalized rows, the old presentation is a single chain.

For `[false,true]`, `touched=0` and new color is 1; for `[true,false]`, touched
is 1 and new color is 0. Both match the proof. Appending the entire old tail to
the touched side and x to its opposite keeps old colors fixed. In the
both-included branch, a live Prefix directly gives the tail cut; otherwise no
tail event belongs to the aggregate. A suffix join finalizes the old tail as
color 0 and x as color 1; normalizing the old Prefix after these rows exist is
necessary and is done in the correct order.

Each principal ideal is the exact aggregated predecessor ideal plus x. Raising
the cutoff of x's color includes only true predecessors because that color's
previous maximum was included; the incomparable side's cutoff is unchanged.
The resulting certificate remains an ideal and future parent aggregation can
therefore rely on its monotone chain-prefix semantics.

## Historical snapshots

`Snapshot {n,frozen}` preserves a historical displayed two-chain cover without
an expression root. Events below its saved frozen boundary use permanent
colors; the historical unresolved tail has logical color 0 irrespective of its
later permanent assignment. That tail was an ordinal singleton suffix at the
snapshot time, so appending it to color 0 was valid. Both saved bounds are
immutable and all consulted permanent colors precede the saved boundary. Thus
old snapshot interpretation also survives subsequent finalization.

## Accounting and limits

Run insertion calls append at most twice, and empty appends allocate nothing.
Dense finalization fills each event row once, yielding the proven total linear
row work but a potentially linear single operation. The run backend avoids that
logical interval-expansion work with logarithmic lookup. Vec growth can still
copy existing physical memory; no worst-case physical-allocation claim follows.
Both backends retain one principal certificate per event plus snapshots in this
prototype. The counters measure parent certificates and index accesses, not all
CPU instructions or performance percentiles.

The supplied increasing arrival-ID sequence is part of the sequential online
model. Allocating those IDs and publishing frontier changes concurrently with
multiple writers is a later protocol problem. A fixed total order of IDs does
not itself impose dependency edges, but obtaining it on hardware may have a
coordination cost. Safe concurrent old-certificate access additionally needs
stable index storage/publication; immutable logical fields do not make Vec
reallocation safe for unsynchronized readers.

## Separate independent mathematical evidence

`check_frozen_cuts.py` constructs explicit finite posets without using this Rust
implementation. Its accepted receipt covers all width-two posets through six
events, every ideal, retained historical certificates, all certified pairwise
union/intersection, every parent subset with repeated/reversed variants,
width-three rejection, equivalent run/row lookups, and old membership during
partial finalization. The parameterized proofs remain F1–F6 in FROZEN_CUTS.md;
finite enumeration is not promoted to a proof-kernel formalization.
