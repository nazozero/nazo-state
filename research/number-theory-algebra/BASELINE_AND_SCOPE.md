# Baseline, first-round lessons, and comparison contracts

The engine baseline is commit `306d40af3cbf2fa591ddc7735064078ce2000903`.
The required compiler was installed and directly checked: Rust 1.100.0,
commit `0ef1bc386059596dada8fb65b50425aab2ea637a`, LLVM 23.1.5;
Cargo 1.100.0 (`3acc79c0c`, 2026-11-05), x86_64-unknown-linux-gnu.
All new research code uses Edition 2024. Production source is not changed.

## Baseline source obligations

Read `src/store.rs` and `docs/semantics.md` at the fixed commit. A random keyed
hash routes into a protected shard and hashbrown table. Borrowed callbacks run
while protected; a native payload is not copied. A supplied replacement callback
runs once, and staged changes do not publish after callback panic. Transactions
lock their declared key footprint and publish together. Time is observed after
protection, with one instant per transaction. Synchronous durability requires
stable complete records before publication and acknowledgment. Reclamation,
precise expiration and crash recovery cannot be replaced by a mathematical
summary without a separate proof.

## First-round records actually read

These are authorized first-round inputs, not contemporaneous round-2 results.

| Pinned input | Relevant outcome for this study |
|---|---|
| #2, `176f2823…`, concurrency `theory.md` and `kernel-review.md` | Orthogonality/commutativity do not prove atomic observation. Borrowing and owned extraction need explicit lifetime protection. Stronger one-lock-per-pair controls overturned attractive write claims. |
| #3, `5fc11dd7…`, data-layout `README.md` | Word-paired layout won dependent reads but lost independent reads and mutations. Equal final maps retained different overflow after rotation. Quotienting and permutation/rank machinery need prior-art attribution. |
| #4, `077272bb…`, `ROUND2.md` and `HORIZON_LIMIT.md` | Avoiding leaf reads did not repay maintenance; a simpler occupancy control removed the exceptional favorable case. A count at an old horizon cannot certify a new horizon, whereas an exact minimum refutes an unrestricted small-summary lower bound. |
| #5, `9353124e…`, `factorization.md` | Equal deadlines now do not imply shared future updates. A stale scalar minimum does not reveal a concurrent writer's update; CAS repair requires additional evidence/exclusion. |

Full commit IDs and source links are in RESUME.md and Issues #2–#5. First-round
timings are evidence about those experiments, not measurements from this study.
No new claim will pool their rows with this study's runs.

## Comparison tiers

1. **Exact bounded-page kernel:** at most eight arbitrary distinct `u64` keys,
   stable supplied prehash, arbitrary native V, exact hit/miss, replacement,
   removal, full-page insertion rejection. Single-threaded exclusive mutation;
   borrowed `&V` lifetime protected by Rust borrowing. All controls get the same
   key/hash/value inputs. No TTL, transaction, concurrent lifetime, or durability
   performance claim can follow from this tier.
2. **Exact dynamic dictionary:** only if the page hypothesis survives, supply
   growth, shrink/overflow management and arbitrary key routing with all costs
   charged. A fixed page is not a hash table for unbounded n.
3. **Complete state engine:** only a surviving integrated candidate can be
   compared as a replacement for Baseline, Kevy Embedded or Valkey. Read,
   live/expired TTL, update, NX, transaction, panic and persistence contracts
   must match. Existing unchanged-engine reference runs can describe controls,
   but cannot establish a candidate engine win.

No eager engine integration is justified if a candidate loses its strongest
same-layout kernel comparisons. That is a scientific rejection gate, not a
reason to present an incomplete kernel as a completed engine.

## Hardware evidence boundary

This workspace exposes nine vCPUs, an Intel Xeon Platinum 8573C model, about
9.7 GiB memory, process affinity and /proc. It does not expose /sys, cgroups,
physical-core sibling topology or exclusive-host allocation evidence. Pinning a
process only constrains that process; it does not certify exclusive physical
hardware. A serialized affinity-pinned local run is diagnostic unless stronger
isolation evidence is obtained. A formal runner must record a verifiable
resource reservation, stop overlapping experiments, and keep all trial data.
No formal isolated-hardware result is claimed at this checkpoint.

