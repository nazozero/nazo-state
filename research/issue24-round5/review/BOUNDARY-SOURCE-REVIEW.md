# Fixed-tree incidence coordinates: independent proof and source review

Reviewer: `bounds_review`, 2026-11-29. Targets:
[INCIDENCE-COORDINATES.md](../theory/INCIDENCE-COORDINATES.md) and the new
[`boundary/`](../boundary/README.md) crate. This review used file inspection
and symbolic derivation only. No compiler, formatter, test, example,
measurement executable or benchmark was run by this reviewer. Successful
language gates and timings require separate retained receipts.

The root selected the fixed-tree scope and the hardware agent authored the
construction and crate. This reviewer contributed the observation that a
separate tag cache is optional; that observation is therefore not claimed as
an independently originated result of the source author. The complete
identities, native lifecycle implementation, workload and oracle were then
checked separately below.

## 1. Verdict and exact scope

**No mathematical or implementation correctness blocker found in static
review.** A fixed rooted-tree coordinate system provides simultaneous bounds
on current query support, correction update support and coefficient repair
under native membership changes. The tree, row/column universes and operation
interface remain fixed. The derivative sets encode current incidence, not
historical edits and not key existence.

The selected binary heap tree is the only new executable candidate. The path
derivative/Fenwick version is proof-only. General invertible transforms and
chart conversion identities are also proof-only. No runtime switching,
automatic tree discovery or conversion speedup is implemented or assumed.

Requested documentation refinements were applied before this receipt was
finalized: tree height counts vertices when charging ancestor writes; each
irregular-family draw is seeded pseudo-random rather than a proved
independence model; and the general-tree conversion ledger retains its
degree/output-support costs. A separate theory reviewer also corrected the
overbroad compact-descriptor sentence: a numeric-label interval need not have
few boundaries in the selected tree. I checked the final corrected statement
and its nonleaf-interval counterexample.

## 2. Independent algebra check

Let `H[h,v]` be the current incidence count in the declared coefficient ring.
For a rooted tree, put the missing root-parent coefficient equal to zero and
define

```text
d[h,v] = H[h,v] - H[h,parent(v)],
z[v]   = sum_{u in subtree(v)} p[u].
```

Every coefficient `H[h,u]` is the sum of d along its unique root-to-u path.
Exchanging the two finite sums therefore gives

```text
sum_u H[h,u] p[u] = sum_v d[h,v] z[v].
```

This holds over the stated commutative ring without inverses or divisions.
An incidence edit at v appears only in d at v and at v's children. A tag
edit at v appears in z at v and its ancestors. For the binary heap tree this
means at most three derivative edits per insertion/deletion, at most six per
relabel, and logarithmically many subtree-sum changes per tag update. The
implementation also writes its separately retained tag cache. A nonzero
logical correction can affect many native records without visiting those
records during the tag update; later reads recover their values.

The general matrix formulation is correct: for supplied invertible T,
`z=T p` and `d=H T^-1`. Tag update support is a column of T; incidence repair
support is a row of `T^-1`; raw tag recovery without a separate p cache uses
that same inverse row; each query uses the current support of its d row.
For the tree,

```text
p[v] = z[v] - sum_{c child of v} z[c].
```

Thus z contains exactly the same independent correction information as p.
Keeping both arrays is a locality cache choice, not a new independent
information lower bound. The source charges both. Omitting p would change
the native lookup and membership-repair constants and is not silently
substituted into this experiment.

With L denoting the maximum number of vertices on a root-to-node path and
maximum child count Delta, the capacity inequality

```text
a <= 1 + Delta + ... + Delta^(L-1)
```

is immediate by levels. It gives a logarithmic worst-case ancestor path for
fixed `Delta >= 2`. This is a restriction of the displayed tree transform
and explicit ancestor maintenance, not a general cell-probe lower bound.
The exact chart changes `z'=T' T^-1 z` and `d'=d T (T')^-1` preserve both H
and p. They do not bound the cost of materializing those matrices or finding
a favorable chart.

## 3. Sharp favorable and adverse coefficient cases

All-zero H has no derivative entries, even when native keys and tags remain
nonzero. All-one H has only its root derivative. A subtree indicator has
only its subtree-root derivative. These facts remove the particular dense
`H=0, E=H-J=-J` cancellation scan of the preceding fixed-reference evaluator.
They do not eliminate native records, their residuals or ownership: two
distinct keys in a cell can give zero parity and remain separately readable.

The tree does not make all incidence patterns sparse. In characteristic two,
choosing `H[v]=1+(depth(v) mod 2)` gives derivative one at every vertex,
including the root. Thus a single query can have a derivative support of a.
Conversely a long numeric interval may be easy in the path order and have
many boundaries in the heap tree. These are representation-dependent
counterexamples, not proofs that every decoder must read a values: another
supplied structure could recognize such a family. The source intentionally
includes interval and irregular families to expose this limitation.

The final proof also separates rank from support in the other direction.
For even a over GF(2), `H=J+I` is invertible: a null vector must be constant,
and summing its even number of coordinates forces that constant to vanish.
Yet each row is a constant plus one coordinate impulse, whose tree derivative
has support at most `Delta+2`, hence at most four in the binary tree. The
rank-one depth-parity family in the submitted proof conversely has a-1
derivatives per row. Both statements are exact and provide no claim that
rank alone predicts this evaluator's speed.

The no-free-discovery proposition has the correct information interface. On
an all-zero arbitrary raw matrix, leaving one entry unprobed makes it
indistinguishable from the matrix with that entry toggled. The complete
invertible derivative changes, so zero certification or complete derivative
output requires reading all entries in that entry-probe model. This does not
require extra probes when a maintained summary, trusted descriptor or native
update stream already supplies the coefficients. It also says nothing
comparable about computing `H p` when p or the query has special structure.

## 4. Native implementation audit

The candidate implements the existing `NativeState<V>` interface with the
same entry field types, full u64 equality and deterministic
`BuildHasherDefault<DefaultHasher>` policy as its two peers. Box payloads are
owned by exact keys. A borrowed `View` obtains `&V` through `as_ref()`.

The update paths preserve the algebra:

- Insert computes `residual=value XOR tags[row]`, updates the residual
  column, and toggles the node/child derivative entries only after a vacant
  key is established. A duplicate returns the supplied payload.
- Remove repairs the residual column and those derivative entries, then
  returns the same owned Box. A missing key does nothing.
- Relabel compensates by old and new tags, repairs old/new residual sums,
  and toggles both incidence locations. A same-label relabel returns
  immediately. Equal row or equal column cases also satisfy the algebra;
  intermediate toggles cancel when coordinates coincide.
- Absolute set changes one residual and its column cache while leaving
  incidence and correction tags unchanged.
- A row XOR changes the tag and exactly its ancestor subtree sums. Column
  evaluation starts from the residual column and reads the current boundary
  set's subtree sums. Feedback uses the existing operation's old-column
  source before the row update.

The fixed valid-label precondition is unchanged. This review does not claim
panic-atomic behavior for invalid labels. For valid inputs, duplicate/missing
paths, fresh incarnations after prior tags, same-Box removal and sequential
borrowed reads have the intended behavior. Payloads are not cloned or
traversed by bulk actions, and map growth/relabeling moves Box handles rather
than their owned payload addresses.

The three source tests are meaningful and separate from the existing crate's
tests: operation-by-operation comparison with literal current values over
five shapes and mixed histories; exact constant/zero/subtree boundaries plus
complete deletion, reinsertion and absent/duplicate operations; and stable
addresses plus exact ownership/drop counts for a non-Clone payload. The
literal oracle uses no virtual tags or boundary sums. Its feedback computes
the old column directly before changing each matching literal row value.
Periodic checks reconstruct actual H from exact keys, then derive child/
parent differences directly and compare the complete stored boundary sets.
These are finite test scripts, not exhaustive history enumeration, and their
presence in source does not itself certify that they have executed.

## 5. Harness and observation audit

The three variants are the unchanged eager peer, unchanged fixed-J reference
peer, and the new tree candidate. Each shape/seed builds the same records and
uses the same deterministic mutation/query trace across variants. Dense
numeric values and one native record per cell remain present even when
additional records cancel the current incidence parity. The subtree family
is a supplied common shape; the interval and irregular families are not
promised to have small tree support.

The imported trace retains its bounded insertion/removal pool and at most 64
baseline relabel anchors. Arbitrary values and label choices within that
trace do not turn it into unbounded adversarial membership churn. The initial
shape is not a permanent bound on current derivative degree.

One timed unit is a mutation followed by a key read and a column query.
Insert allocation and consumption/deallocation of removed payloads are inside
that unit. The expected eager state, input list, trace and topology counters
are built outside operation timing. Warmup uses a separate state; measured
construction starts fresh. Black-box boundaries surround the operation and
state, all operation results enter a checksum, and final keys, labels,
metadata, payload IDs and column values are compared. Timer-heavy latency
mode is separate from throughput mode.

The untimed `Topology` structure stores current raw H bits, not any candidate's
derivative sets. It counts child/parent differences before and after local
incidence changes. The affected coordinates are distinct and its subtraction
uses a subset of the currently counted boundaries, so the unsigned count
repair is valid. Maxima are sampled after complete logical operations; a
same-coordinate relabel's two temporary toggles do not create a reported
current-state maximum. Endpoint candidate index membership is checked against
this reconstruction.

The shared `Stats.parity_members` field deliberately has different meanings:
actual H support for eager, `H XOR J` support for reference, and derivative
support for tree. Likewise eager's index degrees run across columns within a
row, while the other two run across row labels within a column. The README
states this; numerical matching must use the independent common incidence/
boundary fields rather than assume these representation sizes agree.

Reported vector capacities charge both tags and subtree sums. Reported entry
sizes, map capacities and index members exclude allocator overhead, BTree
node slack and live oracle/input allocations. No full memory reduction, PMU
result or physical CPU exclusivity follows from them. All performance claims
must wait for the separate frozen plan, source/binary identity checks and
actual retained measurements.

## 6. Frozen implementation identity

| File | SHA-256 inspected |
|---|---|
| `boundary/src/lib.rs` | `d2d4bc743b2ea0b226ca4ce43040675a496762cdfaf752f7cae0f31dc290b350` |
| `boundary/src/main.rs` | `823acd5252f7161fd08cf7685be18ea2bf3df48e210c3b6246fcfc671ef103b5` |
| `boundary/Cargo.toml` | `21db9ee7f75a5be413c2ac3d2912eeb0c9e200f55775f229fd599c963e2a9de3` |
| `boundary/rust-toolchain.toml` | `928f2ced7ea12731b9a5551f06f6088f9994577f32322b008a37007be103082e` |
| `boundary/README.md` final reviewed revision | `c592b06384564a2c7b833822ac2f3721742e94bcaafff21c0c1a7b0f6a4b122b` |
| `theory/INCIDENCE-COORDINATES.md` final reviewed revision | `2779ab0a5a836aa11add10f899eb0b4e3840de0cb41f6935231414a1dc942477` |
| `dynamic/src/lib.rs` dependency | `2044b1509a7bc9df250e5e97db30e5c98b52a92b74c1ef8348265c7da2a9f6de` |
| `dynamic/src/main.rs` unchanged sibling | `19e1eb4db532d2acea9339c2e0a87e5ca3483dc6c659a05b866e37a4a5eea968` |

The manifest pins Edition 2024 and `rust-version=1.100.0`; the toolchain file
pins Rust 1.100.0. The sole dependency is the unchanged local dynamic crate.
Its manifest, lockfile and toolchain hashes also match the R5 retained source
receipt. The crate forbids unsafe code and adds no external package.
