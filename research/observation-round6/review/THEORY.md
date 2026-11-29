# Sixth-round theory and semantics review

## Scope and authorship

This reviewer authored `theory/ADDRESS_OBSERVATION.md`,
`theory/ROBUST_OBSERVATIONS.md`, `theory/SEMANTICS_AND_COST.md`, and the finite
observation oracle. The checks of those files are self-audits, not independent
peer review. The review of `publication/COMPATIBILITY.md` below is a separate
agent's mathematical cross-check; its author did not write that transport note.
No review here approves merging main.

## Decision correction accepted

The user's updated priority is minimum necessary work and real performance;
originality and unification are optional. The completed abstract observations
are retained only to prevent incorrect cost claims. They impose no implementation
framework or extra feature. A native non-Clone value is movable unless a distinct
address-sensitive/pinning contract prevents it. The main necessary-contract
control must therefore include native inline Swiss.

The Rust `Pin` primary documentation explicitly permits value movement between
borrows and separately defines address-sensitive states. The standard `HashMap`
API does not require `Clone` for basic lookup, insertion or removal. These pages
were opened during review and identified themselves as **1.100.1**. The prototype
and semantic verifier use the requested **1.100.0**, Edition **2024**. No untested
version substitution is claimed.

## Scoped proof audit

- The pointer-color equality requires slab alignment to `16*stride`, a power-of-two
  stride at least node size/alignment, and a true typed pointer into the same
  allocation. It does not authorize reconstructing a pointer from an integer or
  dropping an arena interior through `Box::from_raw`.
- A four-bit color gives exactly the four frozen hash bits. Other capacity levels
  must use the cached full hash or another explicitly charged source. Filtering
  stays independent only while directory/route bits do not overlap its high
  fifteen bits.
- Exact full-hash collisions remain distinct native identities and may saturate
  one allocation color. They must not be deduplicated by hash equality.
- `max_c ceil(n_c/32)` is the **current capacity lower bound**. A grow-only
  allocator's actual slabs are the maximum of that quantity over the history,
  with any initial reserve included. Two surviving records in different slabs
  defeat a false claim that stable native addresses allow free compaction to the
  current minimum.
- The common-witness condition is a mathematical existence criterion. It does
  not construct a fast controller or prove a CPU lower bound. Its fixed-owner
  endpoint assumptions are narrower than arbitrary movable native dictionaries.
- Robust eligibility intersections characterize fixed endpoint matching only
  when identity/slot/capacity assumptions are common to the hidden worlds.
  State-dependent future observations belong in the transcript and cannot be
  hidden in an allegedly observation-free plan.
- The ambiguity/support trade applies to a declared single-leaf query cover.
  Common ancestors and additional indirection change that premise and must be
  costed, rather than being ruled out.

## Independent transport review

Read `publication/COMPATIBILITY.md` sections 2–6 and checked the claims against
their written hypotheses. No additional 22-million-case run was necessary.

1. The source-to-destination minimum rule is sound: each incoming old owner has
   a real included source edge, and that source's lower bound bounds the owner's
   encoded deadline. Extra edges can only weaken the gate. Omitting an actual
   edge can be unsound. Fresh arrivals must be included independently.
2. The cross-anchor converter correctly handles zero as a universal lower bound,
   `M` as the infinity-only value, and interior bounds through monotonicity. It
   assumes finite deadlines encode below `M` and mathematical integer anchor
   arithmetic; actual `Instant` overflow needs the documented conservative path.
3. The time-expanded ancestry identity is correct under the stated no-refresh,
   common-anchor assumptions. It tracks proof ancestry rather than ownership
   ancestry, which explains stale minima propagating without their minimum owner.
4. The split-after-deletion witness invalidates any unqualified one-false-scan-per-
   deletion charge after proof duplication. The narrower fixed-cell claim is not
   contradicted.
5. Native lifetime is correctly separated from expiry evidence. A route color or
   deadline gate cannot prove no outstanding reader, prevent slot reuse ABA, or
   transfer unique destruction responsibility.

This establishes compatibility conditions, not a reason to add expiry transport
to the present map. Under the updated direction, integration is justified only if
the intended whole-engine operation requires it and the measured saved work pays
for the gate work and later loss of precision.

## Prior-art scope

Primary sources opened in this review include the LowFat allocator paper (CC
2016), the 2026 TPHT paper and author repositories, and official Rust API docs.
Allocation-controlled ordinary addresses carrying metadata are prior art. Tiny
pointers, quotienting and cache-line flattened hash tables are also prior art.
This checkpoint may describe its specific equations and measured tradeoffs; it
must not present those general techniques as discoveries.

## What remains empirical or separately reviewed

The finite oracle is not the main-map ownership implementation and checks no
concurrent memory model. Actual unsafe slot initialization/destruction, panic
behavior, owner transfers, callback counts, fairness of comparator workloads,
and real allocation/line costs need their own code and measurement reviews.
No global CPU optimum or complete state-engine improvement follows from the
mathematical statements alone.
