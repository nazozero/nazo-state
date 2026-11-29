# Independent review: active coefficients and future information

Date: 2026-11-29. Reviewer: `independent_bounds`; author:
`future_observability`. This is proof-only review after the C17 executable
source freeze. No Rust file or checker was changed or run for this review.

Reviewed file: `ACTIVE-COEFFICIENTS.md`.

Reviewed SHA-256:
`3f94e8cfa7f0d0aa7cab11d6cf198455a6bab835453b0986f3980760d36c79eb`.

**Decision:** accepted for its stated mathematical models and cost bounds.
The review is independent internal reasoning, not an external proof
certification, a literature priority claim or an execution result.

## Exact future quotient

The span of the reachable affine coefficient set `t+W` is exactly
`P=span(t,W)`. If a high-vector difference is not annihilated by `P`, at
least one reachable coefficient row detects it. The converse survives all
interleaved known additive high updates because the difference between
the two compared states remains unchanged. This proves both directions
of the future-equivalence statement.

The per-residue map given by a row basis of `P` is onto `F^r`, independently
at every residue. Thus the exact finite-field class count is `Q^(rd)` and
the minimum linear dimension is `rd`. The document explicitly fixes the
current public `t,W` in that comparison, permits every initial high pair,
and counts any data-dependent decoder or basis as state. It does not use
cardinality to assert a dimension lower bound for arbitrary encoders over
an infinite field.

`span(t+w,W)=P` makes the basis constant throughout the permitted orbit.
For `r=2`, choosing `(X,Y)` gives one affected fold for a one-factor high
update; for `r=1` the single mixture has the same fanout. The `r=0` case
requires no high-derived residual. Changing the permitted family itself
is correctly excluded from that constant-cost orbit argument.

## Logical mutation and product formulas

The added bulk operation changes the actual low polynomial by `delta G`.
Changing its background coefficient by the same delta leaves the current
defect invariant in characteristic two. This is distinct from a rebase
that keeps the raw polynomial fixed, which must compensate the defect.
The document requires a compact supplied mutation descriptor; it does not
hide parsing or recognition of a long native input list.

Ordinary low/high pair updates, both folded arrays and zero-support removal
obey their stated invariants. The product formula retains the ordinary
`G^2`, background/defect and defect/defect terms, while only the cross term
is reduced modulo `z^q-1`. Its two core folds replace the previous single
current mixture without dropping any carry. Simultaneous coefficient
mutations include the mixed `delta eta G^2` term because the formula uses
the current coefficients.

The revised cost table says **at most** one high and one fold RMW for an
equal paired mutation, and at most one coefficient RMW for a bulk mutation.
This incorporates the reviewer's zero-delta clarification. The query
support and field-product upper bounds then follow from the displayed
loops/formula, with allocator and dictionary costs charged separately.

## Lower-bound scope

The zero-defect subsystem with equal paired high mutations and coefficient
bulk changes is closed. Its first `d` product coefficients reveal the
current mixture after subtracting the known base term. All other product
coefficients follow from the same mixture, so the `Q^(rd)` quotient applies
to that actual product-observation contract. For unrestricted coefficients,
future settings isolate `X` and `Y`, proving the attained `2d` bound.

That bound is conditional high-derived information for the source-free
subsystem. The full raw interface retains `2q` high values and defects;
the proof does not assert `2d` additional cells are compulsory when raw
sources remain available. It instead describes the alternative of paying
to reread them.

For old metadata `c=X`, changing alpha from zero to one introduces `Y`.
If only individual raw `y1` coordinates can supply that missing information,
an unread coordinate can vary without changing old metadata or the probe
transcript, but changes its target fold. This proves the `q` all-residue
and `q/d` one-residue raw-read bounds, including adaptive exact decoding.
The separate `d`-cell write cost applies only to explicitly materializing
the current mixture. The factored representation avoids that layout cost
by retaining two folds and evaluating the current combination lazily.

## Limits retained

The period, coefficient-control subspace and cost model remain fixed.
All arbitrary ordinary point changes are exact but may make defects dense.
The field results are distinct from a u64 product of GF(2) lanes. The
document makes no concurrency, transaction publication, durability, hardware
speed or global originality assertion. Its additional periodic-difference
literature is attributed by the author; this review's acceptance is based
on the supplied proofs, not an independent survey of every cited paper.

