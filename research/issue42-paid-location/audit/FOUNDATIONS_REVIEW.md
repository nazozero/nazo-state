# Independent review of source-envelope transport

Reviewer: `lookup_controls`, 2026-11-29. The reviewer did not author
`theory/FOUNDATIONS.md`, its source-envelope construction, or its finite checker.
The reviewer did author the earlier Box/Arena lookup-control implementation;
the following independent mathematical review is specifically of section 4,
its stated boundary, and the independent reconstruction below.

Reviewed foundation SHA-256:
`8ea03a523ecd34f1c3d32d4211d3bb218f2039bbab2b94a9f7b3b71246198b79`.
Original checker SHA-256:
`bde82fc0c6ec1b954a4be23d6c07bcc5eb2752d114c215f1c79ff29e37356e07`.

## Mathematical judgment

The same-anchor transport rule is sound for unchanged deadlines. A source lower
bound is valid for every member, so restricting source membership to its moved
subset cannot invalidate that bound. The destination minimum of its existing
bound and all contributing source bounds is valid for retained and incoming
members. The proof requires actual ownership incidence and guard-covered
publication; it does not provide free destination discovery or edge deduplication.

The anchor transform is the strongest scalar consequence of the disclosed
source inequality on the stated integer-time domain. At a positive finite code
`l`, compatibility is exactly `t >= a+l` (plus infinity), so monotonicity attains
the destination infimum at that finite threshold. Code zero carries no finite
lower-time information, and the separated infinity code excludes every finite
deadline. Saturation at `M-1` does not invalidate the positive finite threshold
argument. Checked `Instant` addition with fallback zero is conservatively valid,
but this fallback is deliberately not claimed optimal.

During review the original anchor example used the safe-but-weaker copy
direction. The author corrected it to `a=0, b=100, l=10, deadline=10`: source
code 10 is compatible, destination code is zero, and naively copying 10 can
skip a due resident. The transform formula itself needed no correction.

The strongest-component claim is properly restricted to incoming-only groups,
the disclosed bounds/incidence observation, admissible codes, and no extra
correlation or exact-minimum witnesses. Assign one incoming resident the
smallest contributing bound and every other resident a compatible code. This
attains the predicted destination minimum within an indistinguishable concrete
state. The argument does not establish the same optimum after adding extra
state constraints, retained-witness correlations or stronger observations.

The two exact positive families are valid: an infinity bound makes every
member nonexpiring, and uniform exact source codes preserve exactness under
regrouping. These are restricted no-precision-loss families, not a restriction
of the general API to those TTL patterns.

The contamination example refutes an extension/deletion-only debt bound after
source-envelope transport: unchanged native deadlines can spread a stale low
source bound into distinct destinations. The amended charge to group
precision-loss events is valid under the explicitly injective, unclipped
encoding premise. After exact refresh, the next false scan requires at least
one intervening precision-loss event for that group. Initial debt and each
damaged destination group of a batch need separate charges. This counts scans,
not constant native work; occupancy and real deadline visits remain charged.

## Independent finite reconstruction

`check_foundations_independent.py` enumerates observations first, then all
compatible concrete states; it does not call or import the author's checker.
It reproduces the exact optimum separately for each destination and reconstructs
the independently stated anchor and coordinate domains. The run recorded in
`foundations-independent.json` verifies:

- 1,600 source/destination/bound observation fibers;
- 57,600 compatible concrete-state assignments;
- 200 anchor/bound combinations and 2,850 compatible deadline cases;
- 116 machine-width coordinate boundary cases.

The script also verifies the original checker hash against its retained JSON and
checks the unsafe direction of unconverted anchor copying. These bounded checks
support the scalar specification; they are not a proof-kernel acceptance,
native Rust execution, performance experiment or worldwide originality audit.

## Acceptance boundary

No mathematical blocker remains in the reviewed section. The document properly
credits conservative abstraction/minimum certificates, marks the new candidate
unimplemented, and distinguishes elimination of deadline interpretation from
elimination of cache-line loads. Its next meaningful experiment must pay for
relocation **and subsequent sweeps**, with the exact-incoming direct-native
control retained. A timing result for the current exact-incoming table cannot
be attributed to the source-envelope alternative.
