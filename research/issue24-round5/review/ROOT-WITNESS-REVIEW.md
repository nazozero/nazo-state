# Independent static review of the root-authored verification witnesses

Reviewed source: `verification/src/main.rs` and `verification/src/lib.rs`
in this round-five subtree, before any execution. Reviewer: the hardware/
prototype agent, which did not author these verification files. This review
claims source reasoning only; compiler success, executed checks and counts
must be supplied by the separate source-bound execution record.

## Fixed-overwrite finite checker

The predicted side computes all three stated conditions: output-image
completion in `span(U,E_J)`, observation sufficiency for `L+P_J`, and
observation sufficiency for `C P_J`. The bit operations implement these
matrices correctly: toggling coordinate `j` of column `j` adds `P_J`;
masking each cache row by `J` multiplies that row by `P_J`.

The independent side does not call these conditions or use their matrix
factorization. For each controller value `p`, it partitions all raw vectors
by the observed pair `(Cr,r_I)`. In each complete fiber, it enumerates a
common controller change and common assigned raw-cell values. It checks
the complete logical output against `(I+L)(r+Up)` and separately requires
the correct new cache `Cr'` to be constant across that fiber. That last
test is exactly what an arbitrary deterministic cache-output function could
compute from the common transcript. A different output tuple is allowed for
each fiber and `p`, so the oracle permits nonlinear computations.

The nested loop labels are correct: a failed raw input rejects only the
current assignment; success exits the complete candidate search; no common
candidate rejects the case. `cached_output` resets for each candidate. With
`n<=2`, bit widths and shifts stay within `u8`. The generated subspaces are
closed spans with one stored basis per distinct subspace. Coverage therefore
means every such `U`/`C` subspace pair, every binary `L`, and every fixed
read/assignment mask at dimensions one and two. It does not mean every
redundant matrix presentation or a proof for arbitrary dimension.

No circularity or correctness fault was found. The checks that both
cache-only obstructions and blind-overwrite escapes occur are meaningful
discriminators; their actual counts are not asserted by this static review.

## Native cohort TTL witness

For a record with residual deadline `r` and cohort offset `p<=0`, liveness
is exactly `r+p>now`, implemented as `r>now-p`. `shorten` only decreases
`p`; `advance_to` only increases `now`. Until an explicit replacement or
successful live renewal, a dead record therefore cannot become live.
`renew` checks current liveness before changing its residual deadline, so
it cannot implicitly revive a dead record. A renewal to a deadline at or
before `now` immediately makes the record inaccessible, which agrees with
the declared strict expiry boundary.

Using checked `now-p` avoids underflow in an effective deadline. If that
threshold exceeds `i128::MAX`, every representable stored residual is
expired, so returning `None` is correct. Failed checked subtraction in
`shorten` or `renew` occurs before assignment and leaves the existing
state unchanged. Invalid-cohort insertion likewise does not modify the
map. The input value is consumed by the fallible insert API, an ownership
choice rather than a retained-state mutation guarantee.

The direct-deadline test uses complete effective deadlines, mutates them
literally for each cohort shortening, checks renewal against direct
liveness, and removes expired records on sweep. It does not reuse the
virtual-offset calculation. Every key's visible existence is compared after
each step. The transcript is deterministic and bounded; it is not exhaustive
over keys, durations or histories.

Payloads are `Box<V>` and the example type is non-Clone. Hash-map record
movement does not move its boxed payload. The pointer equality check is
within the live object's lifetime and does not dereference a dangling
pointer. After one original record plus 96 others, the first sweep drops
one; inserting a new record and dropping the store yields 98 total drops,
as asserted. The fresh insertion under the same key is explicitly a new
record, not spontaneous resurrection of the old one.

`get(&self)->&V` and mutations requiring `&mut self` provide sequential
borrow discipline. They do not establish concurrent borrowing or atomic
publication. Physical reclamation is deliberately deferred until an
explicit whole-map sweep or ordinary ownership destruction. Logical expiry
does not claim immediate resource release. No semantic fault was found.

## Rank-two basis chart witness

The six ordered pairs of distinct nonzero binary rows are exactly
`GL(2,2)`. The inverse finder checks both coordinate basis vectors. Rebasing
computes the old logical coefficient vector and applies the inverse of the
new chart, leaving the complete dense residual unchanged. Point set removes
the current decoded row offset; bulk mutation transforms the requested
logical direction through the current chart inverse. Direct raw values are
independently materialized and compared after each step.

All six charts occur in the deterministic sequence. The sequence is not an
enumeration of every ordered chart-to-chart transition; any report claiming
all 36 transition pairs would exceed this source's coverage. This is a
separate rank-two row-tag codec check, not an implementation or performance
measurement of rebasing the grid-feedback summaries, and not a general
arbitrary-rank dynamic-basis algorithm.

## Review outcome

Accepted for the stated source-only correctness scope. No blocking defect
was found. Preserve the finite bounds, explicit reclamation, overflow policy,
same-key replacement distinction and chart-coverage qualification in the
execution report. The parameterized theorems still depend on their written
proofs and independent mathematical review.
