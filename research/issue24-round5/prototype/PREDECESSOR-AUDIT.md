# Fixed predecessor audit: what the dense reversal establishes

Read-only audit of #32 C4
`c6e756f72f40f74ea821a45642817abc6c10715a`, in particular
`research/hardware-round4/SUPPLEMENTAL_RESULTS.md`,
`supplemental/driver.rs`, and `HARDWARE_MODEL.md`. The measured supplemental
source is C3 `17c4ca28c8e4dea141d6d5a52ea5f82f6537c64f`; C4 adds reporting.
No historical test or measurement was rerun for this audit.

## Exact observed operation

Each factor has `2q` words. An operation XORs the same supplied delta into
one factor's low and high positions at one index, then asks for one exact
length-`2q` cyclic-product coefficient in 64 independent GF(2) lanes. It is
not multiplication in GF(2^64). Input factors and output digests are checked
against complete logical arrays. Both measured representations keep the full
logical factors available.

The equal-pair update preserves the difference support exactly. Thus the
screen measures neither support creation/cancellation, arbitrary point
updates, representation transitions nor mutable periodic coefficients.
The inherited implementation supports some of those operations, but their
correctness tests do not supply their hardware costs.

## Dense failure mechanism and limits of the inference

The sparse coefficient routine performs `Dx+Dy+min(Dx,Dy)` support visits,
`Dx+Dy` high-array reads and up to `min(Dx,Dy)` BTreeMap searches. The last
term computes the ordinary difference/difference product and must preserve
upper-half carries. Folding that term modulo `z^q-1` would be incorrect.
These source-level operations are established by the frozen source, not
inferred from wall time.

All eight measured #24 hot traces had zero allocator calls. The dense
reversal cannot therefore be assigned to allocation calls within those
traces. Cache misses, branches, CPU cycles and moved bytes were not measured;
they must remain unknown. The tree adds real searches and traversals, but
the timing data do not apportion its causal physical cost among those
mechanisms.

At `q=4096`, the historical median is 32.617 ns with two defects per factor
and 231933.148 ns with full support, against 12000.521 and 12377.388 ns for
the corresponding direct controls. These are source-bound exploratory
shared-host observations, with three repetitions and no warmup pass. They
are not stable latency quantiles or an engine ranking.

The constructive direct control shows that the logarithmic tree-search
factor is not required by this semantic operation. It does not prove that
every full-support instance needs linear work, nor that simply placing the
same defects in an array removes all avoidable algebraic work.

## A faithful direct control for new experiments

Retain complete `x,y` arrays. Apply every logical mutation literally. For a
coefficient `k`, compute

```text
answer = XOR over j in [0,2q) of x[j] AND y[(k-j) mod 2q].
```

The predecessor uses a conditional subtraction to avoid division in the
inner loop. A new control must charge compact bulk operations by actually
updating all affected array entries, include arbitrary point mutations,
and expose the same raw-read interface. It must not silently omit input
decoding, initialization, normalization or conversion when those are the
operation being measured.

This is a straightforward exact reference, not an assertion about the best
available mature convolution algorithm. Any new same-machine comparison
must rerun its newly frozen control with the new candidate, not divide by
the historical numbers above.

## Boundary with C19

C19 `ACTIVE-COEFFICIENTS.md` already proves retaining separate fixed-period
folds `X,Y` so that logical changes of `alpha,beta` only change parameters.
It gives arbitrary point-update correctness and the simultaneous mixed term.
Implementing that exact theorem supplies a previously missing executable
witness. It is not by itself a new round-five theoretical result. Changing
the physical defect container likewise needs no new algebra and cannot be
presented as the requested mathematical breakthrough.
