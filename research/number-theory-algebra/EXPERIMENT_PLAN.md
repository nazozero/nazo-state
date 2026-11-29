# Pre-measurement plan

Status: frozen hypothesis/measurement design before any new timing run. A later
source-freeze commit and environment manifest must identify executable content.

## Primary comparison

Compare C1 and, after independent proof review, C2 against scalar full-key scan,
packed-byte SWAR tags using exact keys, and hashbrown 0.17.2 raw HashTable.
All operate on at most eight slots, same key/hash/value streams, native borrowing,
and exact absence. Stable supplied hashes are explicit component inputs, not
a claim to have a secure universal engine hasher. Full-capacity insertion returns
the untouched value and leaves the state unchanged.

Required adversaries: all equal residues, equal full hashes with distinct keys,
zero residue, maximum u64 key, deleting a representative with surviving collision
members, every hole position, repeated remove/reinsert, and failed full insertion.
Check native non-Clone values and destructor counts separately from scalar timing.

## Workloads fixed before timing

- Occupancies 1, 2, 4 and 8; independent hit, miss, alternating hit/miss,
  value overwrite, and remove/insert rotation.
- Ordinary mixed residues and deliberate residue-collision cases. Use at least
  five deterministic seeds/layouts; retain every trial, without outlier removal.
- Compare hot pages and a population of pages; use the same page selection for
  every implementation. Where feasible add a dependent chain whose next query
  comes from the actual previous value.
- Report construction/tuning separately and include it in lifecycle totals.
  Separate mutation timing prevents a read-only win hiding expensive repair.
- Query outputs and final exact maps must agree with an independent oracle.
  Preflight and timing must use the same operation contract. No API-error-as-
  success counters. Record actual successful operation count and digest.

Measure aggregate elapsed ns per operation, complete per-trial counts and bytes.
Aggregate means are not P95/P99. Do not add request sampling overhead without
stating it. Hash/table overhead, alignment, allocator-requested capacities and
extra metadata must be reported honestly. Compiler flags must match controls.

## Resource and reproducibility gate

No source or compilation activity overlaps measured trials. Serialize the matrix
under a reservation lock, pin one declared vCPU, record affinity, versions,
source/binary hashes, order, seeds, size and wall/CPU timing. Store each completed
trial durably before starting the next. If physical or exclusive-vCPU reservation
cannot be independently verified, label the whole local run **diagnostic** and
do not present it as the user's requested isolated formal experiment.

Complete engine comparison is gated on a surviving candidate with equivalent
TTL, concurrency, transaction and persistence behavior. Baseline, Kevy and Valkey
reference runs alone cannot substitute for this gate. Use the same Rust1.100.0
for Rust references; record Valkey's actual C toolchain/version separately.

## Decision rule

Accept a candidate for further integration only when it has a reproducible
advantage against the strongest matching control, a useful memory/update budget,
and no unresolved exactness/ownership defect. Reject a universal-speedup claim
if hit/miss/update or collision adversaries reverse it. A correctly proved
read-elimination lemma may survive even when total performance does not.

Do not extend a losing kernel into production merely to create a PR. Record the
failed cost inequality and choose a mathematically different next discriminator.
The overall research Issue stays open; a negative candidate result is not proof
that the original research objective has been achieved.
