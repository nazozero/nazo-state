# Prior-art audit: local residual publication

Issue: [#25](https://github.com/nazozero/nazo-state/issues/25). Date: 2026-11-29.
Fixed parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Status: targeted primary-source review, not a priority search or a proof of novelty.

The specific candidate reviewed here stores an atomic edge record containing a
base, an operation generation, a delta and a revision. A vertex reader combines
incident bases and groups deltas by generation *before* consulting operation
phases. A zero coefficient removes that phase from the answer. This document
distinguishes that proposed interface from mechanisms already in the literature.
It does not certify the candidate's implementation or concurrency proof.

## 1. Primary sources and exact relationship

### HFP02 — descriptor discovery and one decision word

Harris, Fraser and Pratt, *A Practical Multi-Word Compare-and-Swap Operation*,
DISC 2002, [author-hosted paper](https://www.cl.cam.ac.uk/research/srg/netos/papers/2002-casn.pdf),
Sections 4–5, Figure 2, PDF pages 5–8.

Their CASN installs descriptor pointers in target locations, changes a descriptor
status, then removes pointers. The logical value at a descriptor-bearing location
depends on its old/new fields and the decision status. Readers discovering a
descriptor help its operation. RDCSS binds acquisition to an undecided status.

**Consequence:** local discovery through touched cells, a common decision word,
and interpreting transitional cells through a descriptor are established. Those
ingredients alone cannot be presented as the invention of Issue #25. The
candidate's proposed algebraic phase elimination is a separate property.

### GKMZ20 — delayed cleanup and the scope of a CAS lower bound

Guerraoui, Kogan, Marathe and Zablotchi, *Efficient Multi-Word Compare and Swap*,
DISC 2020, [published paper](https://drops.dagstuhl.de/storage/00lipics/lipics-vol179-disc2020/LIPIcs.DISC.2020.4/LIPIcs.DISC.2020.4.pdf),
Sections 1, 3, 4; Theorem 4; Listings 1–3.

Leaving completed descriptors installed and separating logical completion from
cleanup are explicit design choices. Their uncontended construction uses
`k+1` CAS operations. Theorem 4 states an existential execution bound of at least
`k` CAS locations for lock-free, disjoint-access-parallel `k`-CAS with more than
`k` processes. It is not a bound for every update, every reader, a single-writer
swap, or every coded representation.

**Consequence:** lazy cleanup is prior art; this theorem cannot prohibit the
finite residual construction. A later claim about general MCAS must revisit all
its premises, especially progress and disjoint-access parallelism.

### AADGMS93 — equal-version collection and bounded alternatives

Afek, Attiya, Dolev, Gafni, Merritt and Shavit, *Atomic Snapshots of Shared
Memory*, JACM 1993, [paper](https://groups.csail.mit.edu/tds/papers/Shavit/JACM93.pdf),
Section 3, Figure 3, Lemma 3.1; Section 4, Figure 4.

Equal sequence numbers in two complete collections certify a common interval.
Retrying alone is not wait-free; their algorithm adds helping. Their bounded
construction uses handshakes rather than assuming finite counters never wrap.

**Consequence:** version validation is an inherited correctness technique. A
local double collect may be a deliberately small first construction, but is not
a newly discovered snapshot primitive. A no-wrap finite experiment does not
prove an indefinitely reusable finite-state algorithm.

### AB17 — descriptor reuse is distinct from retained-object reclamation

Arbel-Raviv and Brown, *Reuse, don't Recycle: Transforming Lock-free Algorithms
that Throw Away Descriptors*, 2017,
[author preprint](https://arxiv.org/pdf/1708.01797), Sections 5.1–5.3, Figure 6.

Their weak-descriptor interface can invalidate an old descriptor when its
owner reuses a slot. Generation checks detect invalid accesses; mutable fields
and sequence information are updated together. Its proof assumes unbounded
sequence numbers, and the practical discussion explicitly acknowledges
wraparound ABA.

**Consequence:** “fixed slot plus generation” is prior art. Invalidating a scalar
phase lookup may permit retry; it does not authorize accessing freed memory or
invalidate an already returned native borrow. The candidate must state which
of these interfaces it implements.

### Amram16 — the query function is part of the atomic-object specification

Gal Amram, *The F-snapshot Problem*, SIROCCO 2016,
[conference preproceedings](https://sirocco2016.hiit.fi/preproceedings/The_F-snapshot_Problem.pdf),
Sections 1–3 and related work.

An F-snapshot returns a function of an instantaneous register vector rather
than the vector itself. The paper focuses on bounded reader-accessible registers
when the function has finite range. Its related work identifies Jayanti's
earlier `f-array` abstraction, whose aim includes exploiting the queried function
to improve costs.

**Consequence:** specializing atomic observation to a function is established.
The present task needs its own local incidence construction and proof. This
review did not obtain Jayanti's 2002 full paper and makes no fine-grained claim
about its internal algorithm; the author listing and DOI are recorded separately.

### SP24 — algebraic correction of pending aggregate updates

Sela and Petrank, *Concurrent Aggregate Queries*, 2024,
[full author preprint](https://arxiv.org/pdf/2405.07434),
Sections 2, 4.1–4.4 and Appendix E; also a
[DISC 2024 brief announcement](https://drops.dagstuhl.de/storage/00lipics/lipics-vol319-disc2024/LIPIcs.DISC.2024.53/LIPIcs.DISC.2024.53.pdf).

They define subtractive aggregate functions using group structure. Queries
combine versioned aggregate fields with effects of relevant announced updates.
The presented algorithms obtain timestamps and consult a global announcement
structure (a per-thread arrangement or a queue), while version lists preserve
the required older fields.

**Consequence:** algebraic correction of incompletely materialized updates is
prior art. The inspected design does not establish the proposed rule of finding
operation generations solely through a bounded-degree incidence row and
canceling their coefficients before any phase lookup. This is a limited
comparison, not proof that no earlier paper contains that rule.

## 2. What could be a defensible contribution

Distributivity already gives, for a fixed collected physical state,

`query(v) = beta(v) XOR XOR_g (k(v,g) * phase(g))`,

where `k(v,g)` is the XOR of the deltas tagged by `g` in the incident edges.
This algebra by itself should not be claimed as a new mathematical law. The
research opportunity is a *complete representation theorem and protocol*
showing that this identity remains usable through installation, publication,
materialization, cleanup, reuse and suspended readers, with charged costs.

The following distinctions are precise enough to investigate:

| Property | Evidence required for a contribution |
|---|---|
| Local discovery | A query derives every relevant generation from its actual incident records; no uncharged scan, cached global phase, or directory lookup is assumed. |
| Phase elimination | The implementation omits phase reads for exactly those grouped coefficients proved irrelevant to the query. Count retained-record reads separately. |
| Temporal binding | The accepted edge observations and the phases used by the decoder have a common interpretable point. A correct equation on a hypothetical snapshot does not supply that point. |
| Publication closure | Every separately atomic transition preserves the logical state except the declared commit. Rebase and tag deletion are included. |
| Reuse closure | A pause across arbitrarily many permitted repairs leads to a valid result or detected retry; ABA and object lifetime are explicit. |
| Generalization | Extensions state which logical updates are admitted, how their deltas are chosen, and which conflicts are real versus encoding-induced. |

For independent Boolean phases in a **fixed physical snapshot**, a nonzero
`k(v,g)` is also a necessity witness: change only phase `g`; the query answer
changes. An exact deterministic observer with no other source for that phase
must distinguish the two assignments. Conversely, coefficient zero makes the
answer independent of that phase. This elementary sensitivity argument does
not prove a fence/RMW/retry lower bound for concurrent histories. The set of
phase assignments realizable in a serial-writer implementation may be smaller
than the independent Boolean cube.

## 3. Read count, metadata and synchronization must stay separate

The parent construction's three probes count stored edge symbols. A richer
atomic edge record, two collections, a generation-to-phase lookup, and any
record indirection are additional charged work. Avoid counting one packed
`AtomicU64` as an arbitrary-width free word: give field widths and admission
bounds, and stop before exhaustion if wrap is excluded.

A result such as “interior phase demand vanishes after complete installation”
would be meaningful even if its first implementation uses more bytes and loads
than a conventional array. It would establish a representation property. It
would not yet establish fewer cache misses, lower tail latency, reduced RMW
traffic under contention, native-value support, or engine performance.

If the implementation still needs validation, saying that a phase is irrelevant
to the *answer* does not imply all accesses associated with the operation are
irrelevant to *safe observation*. Record reads may still require a stable local
view, and indirect records may still require lifetime protection.

## 4. Search coverage and unresolved originality question

Searches covered descriptor MCAS, weak descriptors, atomic snapshots,
function-specific snapshots/arrays, concurrent aggregate queries, and combinations
of cancellation, XOR, descriptors and linearizability. Only primary papers and
author/publisher records above support the comparisons. Unrelated code-search
results, survey snippets and secondary summaries were not used as evidence.

No exact matching incidence-row phase-elimination protocol was located in this
limited search. The correct status is **prior art not yet located for the exact
combination**, not “first ever”. A broader literature review should follow a
stable, explicitly stated theorem and cost distinction rather than precede them
with a priority claim. `SOURCES.json` records inspected endpoints, reading scope
and failed accesses. No source checkout, formal proof kernel, or external
implementation was rebuilt in this review.
