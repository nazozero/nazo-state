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

## Independent pre-run review refinements (before any timing)

The final matrix has seven variants: scalar, high-byte SWAR, residue-matched
SWAR, raw hashbrown, C1, C1 with a selected-lane residue guard, and C2. The residue
SWAR uses the same mod251 projection as C1/C2; the original high-byte SWAR remains
as a standard strong control. C1's selected-lane guard uses already-retained
metadata and rejects every off-root residue before loading a key. This is a
necessary ablation of C2's alleged filtering advantage.

The fast SWAR zero-byte idiom may overmark an adjacent lane through borrow.
Full-key verification keeps it exact, but the ideal tag-set count is not asserted
as the implemented candidate-load count. The guarded C1 gate has the exact-class
property. C2 uses first-optimal closed forms for m=1 (c=1) and m=2 (c=0), and the
full histogram for m>=3; do not manufacture update losses by running unnecessary
search in the easy cases.

Five seeds [11,23,37,53,71], page populations [1,4096], occupancies [1,2,4,8],
and modes [uniform,residue_collision] give 560 separately launched cases.
Each case records construction, hit, miss, mixed, dependent hit, overwrite,
rotation and drop: 4,480 rows. Read operations are 1,048,576 per workload;
overwrite 65,536; rotation 2,048 remove/insert pairs, counted as 4,096 API calls.
Five seeds are five layouts/traces, not five repeats of one identical trace.
Read timing follows initial construction. Rotation is a diagnostic update trace,
not a steady-state full-table churn or shrink/growth experiment.

The build runner forces Rust1.100.0, host target, no features and native CPU flags,
records compiled source/Cargo.lock/script hashes and binary hash. The measurement
runner verifies them and the child's observed affinity. Summarization checks the
entire declared matrix, process exits, row hashes, operation denominators, and
seed-matched cross-backend digests before reporting complete results. Input-trace
allocation/deallocation is outside mutation timers. Removed keys and initial
misses are independently checked after mutations.

Resident bytes mean requested page-object/table-allocation storage, excluding
allocator overhead, query/trace buffers, value-owned allocations, the shared
251-byte inverse table and C2's temporary 251-u16 histogram. This is not RSS or
peak memory. Lifecycle comparisons must use one consistent backend; never sum
separately winning controls into a fictional implementation.
