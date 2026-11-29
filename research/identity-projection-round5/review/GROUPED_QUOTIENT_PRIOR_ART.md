# Grouped route counts: quotient-family prior-art boundary

Reviewed 2026-11-29. The grouped 24-owner construction is a useful strong
control and an exact local representation. It should not be presented as a
new general indexing architecture: its core organization belongs to the
quotient/run/pocket-dictionary family.

## Primary sources and exact overlap

| Primary publication | Inspected section | Relevant overlap |
| --- | --- | --- |
| Pandey et al., [Vector Quotient Filters, SIGMOD 2021](https://doi.org/10.1145/3448016.3452841); [author's course manuscript](https://users.cs.utah.edu/~pandey/courses/cs6968/spring23/papers/vqf.pdf) | Sections 3.2–3.3, especially “SIMD Mini-filter operations” | Mini-filter metadata determines a bucket's fingerprint interval; word-level select and vector comparisons combine interval membership with fingerprint matching. Occupancy metadata, grouping and SIMD filtering already work together. |
| Even, Even and Morrison, [Prefix Filter, PVLDB 2022](https://www.cs.tau.ac.il/~mad/publications/vldb2022-pf.pdf) | Section 5.1, PDF pages 6–7 / printed pages 1316–1317; Section 5.2.2 | A pocket dictionary stores Q quotient lists. Unary header counts delimit grouped remainders. Its query optimization tests SIMD remainder matches before doing expensive header selection, avoiding that work on many misses. |
| Pandey et al., [A General-Purpose Counting Filter, SIGMOD 2017](https://users.cs.utah.edu/~pandey/courses/cs6968/spring23/papers/cqf.pdf) | Sections 3.1–3.2 and 3.5 | Blocked occupied/run-end vectors support word-level rank/select. Enumerating stored hashes supports resizing without original-key access, while changing quotient/remainder widths. |

The Prefix Filter PDF was opened in full. VQF and CQF direct PDF fetches
timed out in this review; their named primary-manuscript sections were
retrieved from the search index. The claims above are limited to those
sections. The author's VQF artifact is
[saltsystemslab/vqf](https://github.com/saltsystemslab/vqf). No historical
performance number is imported as a measurement of the present exact map.

## The concrete stronger representation control

The project's eight five-bit counts occupy forty bits. Applying the pocket
dictionary's unary count convention to the same eight groups needs
`8+n<=32` bits for `n<=24`: represent each count as its zeros followed by a
delimiter one. The occupied owner prefix and group order can remain exactly
the same. This is a direct arithmetic specialization of the cited encoding.

Therefore neither a 72-bit naive per-owner label array nor the forty-bit
counter word is a lower bound on explicit metadata. All three bits per
record can already be represented in the same physical tile with unary
counts and positions. Its price is a different query/update decoder. The
forty-bit word's carry-safe multiplication is a possible CPU advantage over
select; that is an implementation hypothesis to measure with native handles,
not proof of a new storage principle.

The same grouped placement controller can accompany either header code.
Under the project's unconstrained order within a class, insertion rotates
one boundary owner per later nonempty class, and deletion similarly rotates
tails. The seven/eight survivor bounds and the forced-boundary argument are
scoped statements about that family; they do not require inventing quotient
grouping. A vector implementation that shifts many short remainders may
still execute fewer instructions than a sparse boundary controller moving
fewer eight-byte handles. Count both actual handle transfers and generated
instructions rather than assuming one ranking from the other.

## What must be matched in a future complete-map experiment

A useful local comparison would hold fixed 24 owning handles, the same
24 u16 tags, exact cached-hash/full-key validation, native value type,
overflow policy, load and future-bit schedule. Compare the forty-bit count
word, a unary count word and a pure permutation code under the same request
trace. Static decoder tables and generated code must be reported separately
from per-tile allocation bytes.

For query order, compare unconditional prefix/count decoding with a lazy
path that first obtains the SIMD tag mask and computes the class mask only
when a tag candidate exists. The cited Prefix Filter already motivates this
ordering. The grouped prototype's fifteen-bit tags make such an ablation
especially relevant; the frequency of tag candidates is measured evidence,
while an independent-uniform-hash calculation is only a model. Neither
query order can ignore the charged overflow path.

Approximate filter throughput is not a semantic baseline for a complete
exact dictionary. A native-owner adaptation must preserve all equal-tag and
equal-full-hash records, distinguish absent deletion, return borrowed native
values and preserve survivor addresses. Doing that adaptation is necessary
engineering work, but adding a full-key equality check to a filter-like
directory does not establish a new indexing principle; MemC3 is an earlier
exact native-record example in the broader review.

## The research relationship that remains

The project has a defensible comparison among ways of distributing
information across metadata and physical placement. A pure pointer
permutation, binary count fields and unary count fields can represent the
same future class labels with different decoder and recourse costs. The
carry-free prefix product and exact minimum survivor movement inside the
grouped family make that comparison concrete. The future-bit schedule then
connects query support to later capacity transformation.

These are bounded mathematical/controller results. They do not show that
the resulting dictionary beats mature tables, that all costs have been
removed, or that grouping and lazy negative rejection are newly invented.
The local three-bit fixture also permits independently supplied class labels;
changing a label while reusing a serial is not the same workload as a complete
dictionary whose route class is a deterministic function of its immutable
key. The fixture's result must retain that scope.
