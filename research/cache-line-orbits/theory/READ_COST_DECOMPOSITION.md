# Which read path can a certificate optimization actually improve?

Issue #34, after the balanced C7 experiment. This note gives an exact logical
count under the frozen probe invariant, then separates that count from CPU
speculation and timing. It does not predict cycles from record counts.

## 1. A conservation identity for successful queries

For a fixed table, let `d(u)` be the number of preceding regions on record
u's circular route from its home to its containing region. Let `P_i` be the
exact crossing counter of region i. The route invariant gives

\[
\sum_u d(u)=\sum_i P_i.
\]

This follows by double-counting `(record, crossed boundary)` pairs. Each
surviving exact identity contributes once at each strict preceding boundary.
The exact-word map has one descriptor per identity. A generic collision-fibre
map instead counts one directory descriptor per fibre; it must not silently
substitute the number of native keys in a fibre into the same formula.

`CertificateMap::key_slot` first checks exact local membership. It reads the
continuation certificate only after a local miss. Therefore a successful
lookup of u logically evaluates the certificate exactly `d(u)` times, and
examines `d(u)+1` descriptor regions. The final successful region requires
no certificate read. For a traversal querying every key once, both sums above
are exact, whether the query sequence is independent or value-dependent.

The assertion concerns the program's logical successful path. Speculative
execution, prefetching, instruction reuse after inlining, cache residency and
branch prediction are not counted by this identity. It is not a PMU result.

## 2. Apply the identity only where the receipt permits it

In C7's preallocated n=8,388,608 build, each relevant exact-word variant reports
416,073 cumulative overflow increments and zero rehashes before the read
scenarios. Construction starts empty, inserts each key once and performs no
deletion. Under those specific conditions the cumulative increment count
equals the endpoint counter sum. After churn or rebuilding it would not.

Consequently the complete successful-query pass has

\[
\frac{416073}{8388608}\approx0.0495998
\]

logical certificate evaluations per lookup, and about 1.0495998 descriptor
regions per lookup. At most 4.95998% of successful lookups can evaluate any
certificate at all; each such query contributes at least one. Thus at least
95.04002% do not use the getter on their logical successful path.

The raw evidence is `results/c7-word-large.csv` (the initial hit rows and
cumulative work fields). The endpoint route invariant is proved and checked
in `theory/REGION_CERTIFICATES.md` and `verification/CERTIFICATE_REVIEW.md`.

This sharply limits the proposed *causal explanation* for a large successful-
lookup improvement from changing only that getter. It does not give a numeric
wall-time speedup ceiling without a bound on the removed path's actual cost.
In particular, a smaller static instruction sequence in a standalone getter
wrapper does not imply a proportional whole-map successful-query speedup.
Negative queries have a
different exposure: every visited nonmatching region requires a continuation
decision, so the getter change has a more direct opportunity there.

## 3. Why the full-word directory can still have a narrow dependent-read role

The cell places the full key and native owner handle in the same aligned
region. Once that region supplies the matching handle, the next address is
the native value. This offers a concrete dependency-locality hypothesis for
the observed dependent-read behavior. Both the implicit certificate and the
ordinary explicit full-word control share that layout property.

C7 accordingly measures similar dependent-read medians for certificate
(228.976 ns), same-layout side (225.810 ns) and ordinary explicit (228.321 ns),
versus boxed hashbrown (302.213 ns). The common benefit cannot establish that
implicit certificate information is responsible. Hardware counters are
unavailable; generated code and controlled timing would be needed to identify
the actual cache/dependency cause, rather than inferring it from the source
layout alone.

## 4. Negative-query working sets are different from total allocation

The frozen full-word controls allocate 256 MiB of descriptor cells, 32 MiB of
route counters and 256 MiB of native value payload at this size. Boxed
hashbrown reports approximately 272 MiB for its table and 256 MiB for native
payload. These are requested allocation bytes, excluding allocator overhead
and traces; they do not imply that a negative lookup reads every component.

Swiss-table control-byte filtering is documented in the
[primary Abseil design notes](https://abseil.io/about/design/swisstables).
The query-relevant negative-filter working set can be much smaller than the
allocation containing all full keys and owner handles. A total-byte comparison
alone therefore does not explain the negative-query gap. Conversely, adding
a conventional summary filter would be a separate representation and index-
maintenance decision, not evidence that the present implicit cell solved it.

The next global design needs to price the actually accessed routing/filter
representation, its local updates and the native-owner continuation together.
The family-level minimum-mover result does not settle that design question.
