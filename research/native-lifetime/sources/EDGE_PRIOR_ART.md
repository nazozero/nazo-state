# Published MVGC results relevant to edge-support collection

This note records a primary-source comparison for the first C3 source review.
It does not establish originality or reproduce another paper's experiments.
The three papers below are especially close to the proposed use of removal
evidence to avoid scanning unrelated live support. Hazard-pointer and tracing
sources remain recorded in `PRIOR_ART.md`.

## DISC 2021: interval evidence and bounded range tracking

Naama Ben-David, Guy E. Blelloch, Panagiota Fatourou, Eric Ruppert, Yihan Sun,
and Yuanhao Wei, **Space and Time Bounded Multiversion Garbage Collection**.
[Author PDF](https://www.cs.cmu.edu/~guyb/papers/LIPIcs-DISC-2021-12.pdf),
[DOI](https://doi.org/10.4230/LIPIcs.DISC.2021.12).

Section 4 supplies an announcement and range-tracking interface. Deprecating
an object supplies its lifetime interval; intervals containing no announced
timestamp can become reclaimable. Its assumptions explicitly constrain
announcement/deprecation ordering and require distinct deprecated objects.
The range tracker has constant amortized work per operation and a bound
`2H + O(P^2 log P)` on outstanding deprecated objects. Section 5 separately
handles unlinking version nodes. Appendix B also applies birth/retire
timestamps to underlying data-structure nodes, so the relevance extends
beyond reclaiming a root descriptor. [Source: §§4--5, Appendix B.]

**Overlap:** birth/death intervals, removal notification, historical snapshot
protection, and concentrating collection work on deprecated objects are
established ideas. C3's exact D is not a new general lifetime-interval law.

## PPoPP 2023: practical costs of the same reclamation direction

Yuanhao Wei, Guy E. Blelloch, Panagiota Fatourou, and Eric Ruppert,
**Practically and Theoretically Efficient Garbage Collection for Multiversioning**.
[Author PDF](https://www.cs.cmu.edu/~blelloch/papers/3572848.3577508.pdf),
[DOI](https://doi.org/10.1145/3572848.3577508).

The paper combines range tracking with new doubly and singly linked version
lists, DL-RT and SL-RT. It distinguishes identifying obsolete versions from
unlinking them, and compares those choices on multiversion trees and hash
tables. Section 2 explicitly says its new schemes rely on Java GC to
deallocate unreachable nodes. Section 6 uses Java implementations with
integer keys/values and includes all compared MVGC mechanisms in one system.
It reports workload-dependent time/space tradeoffs, rather than universal
dominance. [Source: §§1--3, 6.]

**Overlap:** update/deprecation-driven work instead of indiscriminate list
scanning, and the possible advantage of a simpler linear scan over more
elaborate theoretically bounded maintenance, are already studied. Its Java
measurements are not measurements of C3's native Rust ownership contract.

## SPAA 2019: precise version maintenance and shared functional storage

Naama Ben-David, Guy E. Blelloch, Yihan Sun, and Yuanhao Wei,
**Multiversion Concurrency with Bounded Delay and Precise Garbage Collection**.
[Author PDF](https://www.cs.cmu.edu/~yihans/papers/concurrency.pdf),
[DOI](https://doi.org/10.1145/3323165.3323185).

The Version Maintenance abstraction acquires, sets and releases versions.
Its precise algorithm identifies the final release of an obsolete version;
Theorem 3.4 bounds acquisition by O(1) and release/set by O(P). Its version
representation includes a timestamp and index, with helping for acquisition.
Section 4 separately handles sharing among functional tuples with reference
counts, incremented during path copying and decremented during collection.
The safety condition considers every version containing a tuple.
[Source: §§3--4, especially Theorem 3.4 and Definition 4.1.]

**Overlap:** precise old-root lifetime and shared immutable payload storage
are already separated and solved in a substantive preceding construction.
Neither immutable publication nor retaining exactly the versions still used
can be advertised as originating in this research.

## What is actually being evaluated here

The following is an interpretation of the current C3 code and its own
premises, not a claim that the cited techniques cannot be adapted:

* One common root CAS publishes a fresh View and simultaneously transfers
  its owning predecessor chain. A single collector cuts that chain.
* The null boundary left by a cut controls one-shot delivery of exact
  removed-pointer descriptors. No birth/death counter or generation field
  is stored in the C3 Entry or View.
* Full Root protection can narrow in one slot to an exact native Entry.
  Classification queries those actually retained historical directories;
  it does not maintain a global timestamp range tracker.
* Unique raw Owners permit native non-Clone K/V, final Drop, and delayed
  owning return. Owner arrival and death delivery are separate persistent
  inventories; successful extraction clears both before address reuse.

Those choices form the composition under evaluation. The reviewed source
does not inherit the cited amortized-time or bounded-space theorems. It has
a single collector, per-pass slot scans, an owner hash index, linear scans
of pending deaths, and potentially repeated historical-directory membership
queries. Its writers copy the flat directory and contend on one root CAS.
These costs can exceed range-tracking or tracing alternatives.

The useful local finding is narrower than a new reclamation category: under
the exact predecessor/no-resurrection rule, consumed edge evidence makes
whole-current-support marking and whole-live-owner rescanning unnecessary
for those candidates. Published MVGC already establishes that analogous
retirement information can guide collection. What still needs evidence is
whether this particular no-counter Rust composition improves a complete
execution path while preserving its borrow, snapshot, return and destructor
semantics. This source review supplies no worldwide priority claim and no
hardware result.
