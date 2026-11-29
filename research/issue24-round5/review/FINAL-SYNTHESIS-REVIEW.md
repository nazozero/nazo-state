# Final round-five synthesis: scientific scope review

Reviewer: `bounds_review`, 2026-11-29. Read-only review of the final Chinese
report, recovery checkpoint, continuation questions and index, against the
previously reviewed proofs and three retained numerical campaigns. This
review ran no tests, builds, generators or measurements and edited none of
the root-owned synthesis documents.

## Verdict

**Accepted as a scoped research-stage synthesis.** No substantive numerical
or mathematical correction remains outstanding in the reviewed text. This
acceptance concerns scientific scope and fidelity to retained evidence, not
external publication status, formal proof-kernel certification or approval
to merge production code.

The report now states the full-column-rank U and k-tag assumptions behind
the `n+k` representation-coordinate and `Q^k` gauge counts. It distinguishes
these from the redundant multi-period tag construction. The adaptive
completion optimum is explicitly restricted to its finite-field staged
read/overwrite model with p and s supplied; planning, physical execution and
more general machines are not certified by that recurrence.

The multi-period proof-only result retains integer multiplicities before
field embedding, repeated roots, correct gcd/lcm dimension and the raw
information in query-invisible tags. The fixed-tree result retains both
forward and inverse support, the extra tag locality cache, explicit chart
conversion costs, and the tree-family-only depth/fanout bound. Full-rank
small-support and rank-one large-support counterexamples are identified as
proof examples, not fabricated measurements.

Native-key membership, non-Clone payload ownership, point updates and local
reclassification are distinguished from unimplemented label-universe growth,
concurrent publication, durable transactions and general TTL. The separate
TTL witness's monotone-time/common-shortening assumptions and charged sweep
remain explicit. The measured membership prototypes use full u64 keys with
exact equality and generic non-Clone Box payloads; the report does not
silently extend those key timings to generic strings or the abstract K.
Per-cell native occupancy is correctly described as an
initialization property; relabeling need not preserve one key in every cell.

## Numerical fidelity and adverse results

The report's arithmetic totals agree with the independently reconstructed
campaigns:

| Campaign | Throughput rows | Latency rows | All rows | Latency sample count |
|---|---:|---:|---:|---:|
| Scalar dense actions | 200 | 36 | 236 | 2,359,296 |
| Native fixed reference | 80 | 24 | 104 | 1,572,864 |
| Native fixed tree | 105 | 36 | 141 | 2,359,296 |
| Sum of recorded scopes | 385 | 96 | 481 | 6,291,456 |

The report does not pool these interfaces into a performance ranking or
describe this arithmetic sum as an independent-workload count. It separates
five-run throughput medians from three-run quantile medians, acknowledges
unretained individual latency vectors, and preserves seed-paired comparisons
and full ranges in the linked numerical reviews.

The scalar pure-point/zero-feedback controls and adverse 21.829 ms factored
maximum remain. The native reference's approximately fourfold full-degree
regression, point-only regression, degree-eight reversal and adverse maxima
remain. The tree's zero-incidence improvement is explicitly measured against
the old reference while its loss to eager is retained; interval, irregular,
high-churn and pure-point qualifications are also retained. Its favorable
subtree result is not advertised as defeating an unmeasured specialized
rank-one reference. Such a reference is a possible supplied-structure
control, not a certified globally optimal dynamic engine.

The same-density subtree/interval example correctly separates their initial
8192 incidence entries and 24,576 native keys from derivative totals 128 and
8382. Dynamic boundary degree is allowed to grow; the report gives its
observed maximum 27 instead of charging every query as the initial degree
one. The reference campaign's 615–627 total-exception range is labeled
throughput-only, with 636 given when latency traces are included.

Logical CPU affinity is not turned into physical exclusivity. Missing PMU,
allocator and full-memory evidence is not invented. Wall-clock results and
tails are not attributed to unobserved hardware mechanisms. The report
correctly distinguishes the prototype author's actual-ELF inspection from
separate nonauthor proof/source/numerical review and from the timing operator.

## Recovery and continuation

The top recovery entry states that this finite work package is complete,
the research issues remain open, and no background run is queued. Earlier
source-freeze instructions are explicitly historical. `NEXT.md` proposes new
coordinate, activation and migration questions without asking for completed
matrices to be replayed for better timings. Source/evidence identities,
failure receipts and negative results remain discoverable through the index.
Publication and protected-history integrity are handled by their separate
receipts; this review does not substitute a local file check for a verified
remote commit.

## Document identities inspected

| Document | SHA-256 at acceptance |
|---|---|
| `REPORT.zh_CN.md` | `3c2c99d5e382c1effb51b3419cbc3f4048cac068a2ecadbeaa76614521fdbdf8` |
| `RESUME.md` | `b242de17338232ad433c1522a3f2f5d87a03ef2a70a5a87af97341c741e1bb1a` |
| `NEXT.md` | `362c1b1c0aa59fb7a1dbd9ad22ed1164c2d666f9f8ec86e6b82d5a7743bc8f6d` |
| `README.md` | `89a9cb1a3fbd3579e3f2b399795ace90fd95087e26126d354d3b0372c76210fd` |
