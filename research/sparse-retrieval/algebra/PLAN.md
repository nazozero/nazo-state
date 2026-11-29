# Frozen algebra experiment plan

Parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`; Issue #27 only.

## Hypothesis

For `3 <= H <= 65`, construct `L=H(H-1)` columns over GF(256), each of
weight two, with two nonproportional columns per hint pair and no dependent
triangle. Every target is then recoverable with any two other raw cells
unavailable. A decoder supported on at most three hints costs at most `6H-12`
unit cell probes. This is a fixed linear scalar model with all raw bytes
independent. Availability may change after every operation without recoding.

The theorem is parameterized; a finite batch is evidence for the implementation,
not a substitute for its proof. Classical gain graphs / nonbinary LDPC cycle
codes are explicitly prior art. Global priority is not asserted.

## Acceptance before execution

1. Rust 1.100.0, Edition 2024; standard library only, no unsafe.
2. Independent Python polynomial field arithmetic, Gaussian elimination,
   and direct coefficient/cell-support checks; no imported Rust algorithm.
3. Exhaust all target/forbidden-set pairs for `H=3..8`, `|F|<=2`.
4. Check all column subsets of size 1, 2, 3 by independent rank calculation.
5. Check the rank-deficient four-column obstruction, duplicate-gain and
   singleton-at-capacity negative controls.
6. Exact support-subset optimization for all `H=3` queries; the construction
   need only obey its upper bound, not attain every optimum.
7. A deterministic sequential update/availability history checks unchanged
   coefficients and exactly two hint changes for nonzero coordinate deltas.

Budget: one core, at most 120 seconds for the complete finite batch, interrupt
and retain partial counts if that budget is reached. No timing comparisons,
SAT solving, live #19/#22/#23/#24 data, or original H=5 search is involved.

Recovery: rebuild `gain_family.rs`, run `verify_gain_family.py BINARY RECEIPT`.
The streaming certificates are regenerated; only the small aggregate receipt
and example coefficients are retained in Git. No opaque binary is committed.
