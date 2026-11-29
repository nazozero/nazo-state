# Independent F/P recovery and Q compatibility review

Reviewer: separate compatibility agent; this agent authored the new compatibility
note and finite model, so this is **not** an independent review of its own new
theorem. It is an independent check of the inherited F/P/Q compatibility claims.
A different agent should check the new note before it is presented as reviewed.

## Read-only recovery

Remote #33, #35 comments and #42 confirm P `94f528855` and F `1913b57` as the
latest fixed sources during this continuation. Local copies were read without
modification. The precise P implementation freeze and F measured source differ
from those report commits and are named in `../publication/COMPATIBILITY.md`.

Verified inherited findings:

* F's conservative gate is a lower bound under a monotone, finite-safe encoding;
  it never authorizes declaring one native record expired without its deadline.
* F's destination-encoding obligation rules out transporting an unconverted
  relative scalar between anchors. Hidden native relocation is a real failure.
* F's false-scan accounting has fixed-cell/injective-time/exact-refresh premises;
  it is not a global bound after arbitrary split/merge.
* P C4 attaches unique native destruction responsibility to exact death edges.
  It removes the separate birth Owner index while preserving historical support
  checks. It still has root-CAS contention and O(N) flat proposal metadata.
* P's disjoint frontier does not implement distributed publication. It explicitly
  retains descriptor interpretation, installer closure and descriptor lifetime
  as open obligations. Native Entry lifetime alone is insufficient.
* Q's earlier adaptive cover lemma is restricted to one totally ordered writer,
  nonrepeated complete atomic words and independently safe native lifetimes.
  Reading ordinary SIMD mutable bytes is not authorized by that lemma.

## New contribution requiring cross-review

The source-evidence transport construction avoids individual incoming deadline
reads by taking valid source-group bounds along a complete conservative movement
relation. It includes a cross-anchor converter, a time-expanded proof-ancestry
formula, scan-amplification counterexamples and a Rust finite model.

Potential review traps are explicit:

1. A relation may overapproximate source support, but may not miss an actual
   source of any destination resident.
2. Read the **source gate before destructive reuse** or otherwise retain its
   certified value. Overwriting a source gate before a dependent transfer can
   violate the premises; in-place implementation order needs its own review.
3. A source gate of zero cannot be interpreted as the source anchor date.
4. Native support is an identity multiset. The numerical gate theorem does not
   prove unique ownership, prevent resurrection or authorize borrowing/freeing.
5. Exact cleanup observations remain paid; source proofs can contaminate many
   destinations without their min-deadline record moving.
6. All new positive model counts are finite sequential semantics, not performance
   or weak-memory results. The file does not upgrade the main dictionary to TTL.

No primary-source search performed here establishes worldwide novelty. Abstract
interpretation, relocation validation, RCU and hazard-pointer antecedents are
listed in the compatibility note with direct author/maintainer sources.

## Main prototype review

The separate source review is now in `CODE.md`. This agent wrote independent
`prototype/src/tests.rs` fixtures; the implementation author fixed the observed
native-unwind cleanup issue. No concurrent implementation was added. No main
merge or performance benchmark was performed by this agent.
