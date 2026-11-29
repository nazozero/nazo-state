# Exact algebraic page experiment

This standalone Rust 1.100.0 / Edition 2024 crate compares an interpolation
locator with exact scalar, SWAR-tag and hashbrown raw-hash page controls.
It is a sequential eight-entry kernel. It makes no originality, engine parity
or performance claim, and supplies no TTL, concurrency or durability semantics.

## API and scope

`AlgebraPage<V>`, `GuardedAlgebraPage<V>`, `TunedPage<V>`, `ScalarPage<V>`,
`SwarPage<V>`, `ResidueSwarPage<V>`, and `HashbrownPage<V>` implement the monomorphized `Page<V>` interface:

```rust
use nazo_state_algebra_kernel::AlgebraPage;

let mut page = AlgebraPage::new();
assert_eq!(page.insert(42, 123456, String::from("native")), Ok(None));
assert_eq!(page.get(42, 123456).map(String::as_str), Some("native"));
assert_eq!(page.remove(42, 123456), Some(String::from("native")));
```

Every key must use a stable supplied prehash. Different keys may have identical
hashes. The controls receive the exact same prehash values and perform no
implicit hash computation. This API contract is not a hash-security claim.
Full insertions return `Full<V>` retaining the input without changing the page;
updates return the old value. `V` need not implement `Clone`. Unrelated changes
do not move native values in the six fixed-page variants; moving the page
object itself, of course, may move its inline values.

`resident_bytes()` reports the page object plus requested table allocations,
excluding allocator bookkeeping and heap allocations internally owned by `V`.
Hashbrown's public `allocation_size()` provides its allocation component.

## Algebraic invariants

Let each distinct residue `r = prehash mod 251` have one representative slot `s`.
P is the monic product of `(X-r)`, and Q has degree less than the number of roots,
with `Q(r)=s+1`. Slots have stable physical indices; labels zero and above eight
are invalid. Queries evaluate Q, then reject any label not in the representative
mask before reading keys or payloads. The full exact key is always checked.
A collision bit on a representative enables an exact matching-residue scan.

Insertion of a new root uses the interpolation residual
`Q += (label-Q(r))/P(r) * P`, followed by `P *= X-r`. Removing the last entry at
a root takes `Q mod (P/(X-r))`, then replaces P with the quotient. When removal
changes a representative, a multiple of the Lagrange cofactor `P/(X-r)` changes
that root's label and preserves all others. Duplicate-residue insertion needs
no polynomial rebuild. Updates use bounded linear coefficient/slot sweeps;
there is no full reinterpolation step. The coefficients use exact F_251 integer
arithmetic. All new source has `#![forbid(unsafe_code)]`.

These are established polynomial interpolation identities. Their measured
cost, including tag filtering and exact collision handling, is the hypothesis
under investigation. In particular, a one-root Q is constant at every field
input; negative queries must not be analyzed as uniformly distributed labels.

`metadata()` exposes P, Q, root count, representative/collision/occupancy masks
and packed residues for independent finite analysis. `locator_label()` permits
enumeration of all 251 outputs. `check_invariants()` checks every field element
and every live exact key; it is explicitly outside timed paths.

`GuardedAlgebraPage<V>` is a read-path ablation with the exact same storage and
mutation calls as C1. After Q predicts a valid representative, it checks that
representative's cached residue before reading the exact key. This rejects
every absent residue, needs no tuning, and retains direct physical-slot decoding.
It is therefore a necessary control for C2's proposed filtering benefit.

## Finite selector variant

`TunedPage<V>` wraps the same native page with a representative polynomial
`Q+cP`. Each nonroot input `x` and representative label `s` identifies exactly
one coefficient `c=(s-Q(x))/P(x)` that sends that input to that label. A 251-entry
histogram counts these cases; its first minimum selects `c`. With `m` roots the
histogram sum is `m*(251-m)`, so the minimum is strictly less than `m`. The
selected locator therefore has at most `m-1` false representative preimages and
at most `2*m-1` total representative preimages over the field. This is a finite
counting statement, not a distribution assumption for user queries.

The selector executes after every mutation changing P or Q. Value
overwrites and duplicate-residue changes that preserve the representative do
not retune. Native entries remain at their physical slots. Leading zero
coefficients are trimmed. For one root, every nonzero c yields a bijective
affine locator, so the first minimum is `c=1`; Q+P is materialized directly.
For two roots, Q already gives an affine bijection, so `c=0` is the first
minimum and Q is copied directly. These closed forms skip the histogram,
inversions and multiplications. Three or more roots use the complete histogram.

`tuned_metadata()` exposes the selected coefficient, materialized polynomial,
actual coefficient count and measured finite false-preimage count. Exhaustive
tests independently evaluate every residue and every candidate c. The ordinary
tag control can identify exactly the `m` distinct residue values if it uses
those residues as tags: C2 offers no superior rejection bound. Its potential
benefit is direct slot decoding, which must be tested against its arithmetic
and selector costs. `SwarPage` uses full eight-bit high hash tags. The separate
`ResidueSwarPage` transparently wraps that same implementation and layout,
mapping every supplied prehash to `(prehash % 251) << 56` before delegation.
It stores this transformed hash, uses exactly the algebraic residues as tags,
and adds no arrays or tuning. Full-capacity errors retain the original supplied
prehash. Both variants are needed to separate tag implementation cost from
differences in residue collisions.

## Instrumentation and validation

`diagnostics` is off by default. Enabling it adds per-page counters for metadata
maintenance (distinct-root insert/delete, representative changes, residue
checks, field multiplications and inversions). These exclude the initial exact
lookup and native payload operations. Use separate diagnostic builds; timed
comparisons must leave this feature disabled. `stats()` returns zero counters
when the feature is disabled.

```sh
cargo +1.100.0 test --locked
cargo +1.100.0 test --locked --features diagnostics
cargo +1.100.0 clippy --locked --all-targets -- -D warnings
```

Tests cover every field residue, all deletion positions, representative changes
with other roots present, deliberate residue/full-hash collisions, full-capacity
atomic rejection, stable native addresses, non-Clone values with drop accounting,
exhaustive adjacent-byte SWAR borrow patterns, and randomized histories checked
against `BTreeMap` with stable supplied hashes. Performance runs are separate
from this correctness suite.
