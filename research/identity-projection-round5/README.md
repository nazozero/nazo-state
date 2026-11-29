# Joint identity projections: round-five research for #34

This independent continuation starts at `1778a60935b851e463d02cc05b3a7b50d20b8fd3`
on branch `research/34-identity-projection-round5`. Production code is unchanged.
Rust **1.100.0**, Edition **2024** govern every new Rust artifact.

## Current result checkpoint

Read [the complete Chinese report](REPORT.zh_CN.md) for the completed fifth round.
Seven sequential modes, three frozen source stages, 2,514 complete-map timing
rows, 402 separate census rows and 72 local representation rows are preserved.
The compiled pointer controller substantially improves its reference search
but does not beat the same-layout explicit-bit control on complete maintenance.
No general dynamic-dictionary breakthrough or native concurrent implementation
is claimed. [RESUME.md](RESUME.md) records the exact next recovery step.

## Frozen question

Can the same compact physical projection (i) reject negative queries,
(ii) identify exact-key candidates, and (iii) construct a legal bounded local
relocation or an explicit obstruction, without a separately maintained per-key
locator or move-discovery index? What information must additionally survive
capacity changes and concurrent publication?

The first family uses one 64-byte projection region and three 64-byte owner
regions. A live lane retains a filter plus its admissible-owner-region mask.
The projection generates the complete residual placement graph. An augmenting
path uses at most two old-owner transfers; unsuccessful search yields a
saturated reachable cut. Exact keys, cached full hashes and non-Clone values
remain in stable native allocations. An explicitly charged overflow path and
capacity rebuild make the sequential dictionary total under arbitrary collisions.

This is a hypothesis and scoped construction, **not an accepted new globally
superior dictionary**. SIMD control lanes, partial-key cuckoo relocation,
matching/Hall certificates, boxed ownership and bucket overflow have established
precedents. The research question is the joint closure and physical cost of the
representation, including its transition to another capacity. Independent
review must separate what is inherited, derived here, and still open.

## Frozen controls and acceptance

- Same stable native nodes, complete key equality, cached full hash, exact
  replacement/removal returns, hasher and request trace for all controls.
- A compact-projection finder versus the same admissible placement family
  whose finder must recover eligibility from native nodes.
- A free-placement compact-tile control and hashbrown 0.17.2
  `HashTable<Box<Node>>`; neither is deliberately slowed for comparison.
- Hits, misses, dependent reads, sustained deletion/reinsertion, growth,
  long keys, exact full-hash collisions and non-Clone destruction/address tests.
- Mathematically bounded local moves are separate from whole-map scans,
  allocation, overflow, migration, native reads and synchronization.
- Timings on this shared virtual guest are exploratory. Physical exclusivity
  and PMU admission remain the independent #35 gate. No unavailable counters
  will be inferred from elapsed time or source-level line counts.
- Freeze source/compiler/binary and commands before every timing campaign;
  retain compact complete results, failures and negative findings.

## Recovery

`RESUME.md` tracks the current executable step; `FROZEN_INPUTS.json` records
immutable predecessors. New work is confined to this directory. Parent branches
are read-only. No merge is authorized before independent review.
