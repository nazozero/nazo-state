# Independent static review: periodic residual and sparse defects

Date: 2026-11-29. Reviewer role: `independent_bounds`; authorship of the
construction and Rust source: `future_observability`. Parent checkpoint C15
is `544862f8652e6e9621567d6999e9c80831fbe036`. This review does not modify or
rerun C15's frozen checks.

**Decision:** the parameterized mathematical construction and its Rust
translation pass this independent static review within the stated models.
No source in this review has been executed by the reviewer. Runtime results,
format/lint results, hardware performance and publication identity must be
recorded by the separately frozen execution checkpoint.

## 1. Exact files reviewed

Paths below are relative to `research/round2-complexity/issue24/`.

| File | SHA-256 of reviewed bytes |
| --- | --- |
| `PERIODIC-QUOTIENT.md` | `c0f643bee61a22a870f86471accbf98b0c977c1df79b89d448e1c8c21470a9eb` |
| `prototype/src/periodic.rs` | `8390bb8531c67127494fc95cfb81409f4e8a36b30caff286579672e6bc240216` |

The source was moved from `staging/periodic.rs` to the path above before
this review. Any subsequent source change requires a recorded hash update
and a review of its actual difference; a path move alone is not execution.

## 2. Mathematical checks

The reviewer independently expanded the coefficient formulas rather than
assuming the earlier zero-background implementation transfers unchanged.

* For every positive divisor `d` of arbitrary positive `q`, the identity
  `G(z)(z^d-1)=z^q-1` proves `Gv=G(v mod(z^d-1))` in the length-`q`
  quotient. Neither this reduction nor the proof divides by `q/d` or needs
  it to be nonzero in the field.
* If at least one background scalar is nonzero in a field, the folding map
  onto `c` is surjective, and multiplication by `G` on degree-`<d`
  polynomials is injective by its repeated coefficients. Thus the residual
  rank is exactly `d`. The theorem correctly limits its information lower
  bound to that residual, not the entire raw pair.
* The ordinary product `alpha beta G^2 + alpha G dy + beta G dx + dx dy`
  must remain ordinary. In characteristic two the square has exactly the
  even-multiple support claimed. The separate cyclic cross term repeats
  into both halves. This gives equation (9), including its upper-half
  carries. Both explicit carry discriminators have the stated outputs.
* The pair update changes the high half by `u1`, the defect by `u0+u1`,
  and the one aggregate slot by the fixed coefficient times `u1`. It
  preserves the full representation for arbitrary inputs, including those
  that make the current support dense. Induction uses no history-length
  bound or compatibility assumption.
* The boundary `d=q` gives `G=1`, an unfurled `q`-slot aggregate and the
  same exact formulas. The boundary `d=1` gives one aggregate even for a
  dense repeated background. When both coefficients vanish, the residual
  is zero but the implementation still allocates its `d` zero slots; the
  document explicitly charges that nonminimal allocation.

The construction therefore gives a genuine simultaneous endpoint for the
fixed background subsystem: rank-minimal linear residual, one-slot point
influence and one-slot coefficient observation. It also charges the full
high arrays, sparse defects and aggregate maintenance. It does not prove
that the complete future-observable state has only `d` dimensions or that
changing the background is free.

## 3. Static Rust correspondence

`Factor::new` fuses defect creation and aggregate folding while each low
and high input value is in scope. It borrows the low slices and moves the
high vectors. With both factors this accounts for `4q` logical raw-value
reads. The zero test stores only nonzero current defects.

`Factor::xor_pair` validates its index before any mutation, changes the
high word only for a nonzero high delta, and removes an occupied defect
entry exactly when its XOR becomes zero. `PeriodicProduct::xor_*_pair`
then performs the corresponding aggregate update. The point wrappers
correctly distinguish low-only and high-only deltas. Their correctness is
sequential; this source supplies no concurrent publication protocol.

`coefficient` reads the aggregate at `index % d`. The divisibility
condition `d | q` makes this agree in both halves. Its `G^2` branch uses
`index <= 2(q-d)` and divisibility by `2d`. Each mixed background/defect
branch uses a checked ordinary subtraction and the range `[0,q-d]` before
the divisibility test. In contrast, high-array cross-term indices wrap
modulo `q`. The final defect product also uses an ordinary index and
rejects an index outside `[0,q)`. These are the required three distinct
indexing obligations.

The source's constructor restrictions prevent zero divisors in index
arithmetic and ensure its doubled indices fit `usize`. No use of unsafe
code, payload cloning, deferred defect deletion or event history was
found in the implementation. The test helper clones raw high slices to
build independent test instances; that does not change the constructor's
move/borrow contract.

The arithmetic is 64 parallel GF(2) lanes. Arbitrary u64 masks are not
nonzero elements of a single field. The document correctly states the
rank theorem per active bit lane; machine-word storage and reads remain
the implementation's separate cost unit.

## 4. Cost ledger and prospective tests

Each coefficient calculation performs exactly one aggregate read,
`Dx+Dy` logical high-value reads and `Dx+Dy+min(Dx,Dy)` support visits.
The loops fuse each defect's ordinary-background and cyclic-high uses.
They make `Dx+Dy+1` background predicates, at most `min(Dx,Dy)` sparse
lookups, and at most `2(Dx+Dy)+min(Dx,Dy)+1` AND products. Sparse-map tree
operations and allocator work remain explicitly outside these value
counts and inside the stated time/space ledger. This is an algorithmic
counter claim, not a cache or memory-bandwidth measurement.

The four proposed Rust tests have suitable distinct purposes:

1. The exhaustive test includes all 34,880 binary initial states,
   parameter settings and divisors for `q=1,2,3`, and checks a nonzero
   single-coordinate delta on either factor from every such state. The
   declared initial-state count follows from
   `4*16 + 2*4*256 + 2*4*4096 = 34,880`.
2. The deterministic word histories use six `(q,d)` pairs, including
   non-powers of two, `d=q`, and proper nontrivial divisors. Their
   `6*2,048` iterations combine equal paired, unequal paired and ordinary
   point changes. Sampled coefficients and periodic full checks compare
   against the direct raw cyclic-convolution formula.
3. The `q=81,d=3` zero-defect history performs 10,000 paired rounds,
   checks that current supports stay zero, then creates and exactly
   cancels defects. It tests the claimed history-independent value count,
   not elapsed-time independence of a real allocator.
4. The two carry discriminators reject folding either the mixed ordinary
   term or `G^2` modulo `z^q-1`.

The direct oracle is expressed in the raw length-`2q` arrays, independently
of the proposed background decomposition. These are bounded arithmetic
checks and do not establish performance, dynamic key allocation, TTL,
transaction isolation or durable storage. They are still **unexecuted at
the time of this static review**.

## 5. Review of the companion migration theorem

The reviewer authored `PERIODIC-TRANSITIONS.md`, so does not count their
own reading as independent validation. Agent `future_observability`
independently reviewed its complete proof and reported no blocking defect
for the following SHA-256:

`5dacfd5a66edb2be7f5e6c5df85e35fd01443c32efd76b1bc698bbdd08b9bde5`.

That separate review covered normalized target-column classes, arbitrary
nonnegative read costs, the overlap-graph rowspace intersection, the exact
periodic `delta=e-gcd(d,e)` and `tau=vq(1-gcd(d,e)/e)` formulas, the explicit
optimal read plan, changing-coefficient exceptions, and the distinction
between aggregate migration and full template reconstruction. The formulas
are field-coordinate costs with the stated source-access contract; they
do not silently count a u64 bit lane as an independently probed machine
cell.

