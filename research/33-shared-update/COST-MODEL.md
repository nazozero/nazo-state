# What the API requires

## One counter, one order

With resident nonexpiring counter zero, a successful increment returns the new integer. Any correct completed history of n increments has returns 1 through n in a per-key order respecting nonoverlap. Returning the same ticket twice would be observable even if an independent final-count check happened to pass. The return permutation is a necessary oracle. It is not a proof of all linearizability or of multi-key correctness. Distinct-key increments have no such mutual dependency. A shard lock can serialize them. Mathematical commutativity of addition permits alternative implementations for a counter with a limited contract, but leaves the returned tickets and real-time constraints observable.

The public Nazo callback receives a borrow of the current live value and runs exactly once. A previous value cannot be reclaimed while borrowed, the callback cannot silently rerun after another write, and a panic must leave staged changes unpublished. Replacement or deletion ends the old residency. Native values may have nontrivial destructors. The bounded i64 fixture removes destructor, allocation, expiry and durability costs from the Nazo update. Generalizing counter-specific fetch-add, per-thread deltas, background ownership or optimistic retries would require an independent argument for the native API and concurrent multi-key operations.

## Observable events

| Evidence | Inference |
|---|---|
| Writes to private counters while all workers rotate through four verified shard locks | Cross-worker visits to each lock occur without any inter-caller dependency on a counter. Each application key still has a single writer. |
| All workers visit the same shard sequence and rotate from private to shared keys | Adds logical counter sharing and changes worker record locality. Processes run asynchronously, so the chronological order of acquisitions can change. |
| Change::Keep on resident values | Executes the production exclusive update and its callback with no record replacement or expiry publication. Contention in this arm can arise without modifying the payload. |
| Diagnostic try-write fails | The raw lock word was nonzero at the observed strong compare-exchange. A holder or lock bookkeeping can cause this. The observed interval includes the extra attempt, retry, spin/park/wake, scheduling and clock costs as applicable. A successful CAS may itself require inter-core ownership. |
| Subsequent integer ticket belongs to a different worker | A logical change of updater at that key; it does not reveal which CPU last held the shard lock or which coherence protocol transition occurred. |
| Voluntary/involuntary switches from per-thread getrusage | Counts across each entire worker batch. No unique mapping from a voluntary switch to a given lock or from involuntary descheduling to a given sample. |
| Four workers pinned to one guest vCPU compared with four distinct guest vCPUs | Removes simultaneous execution on distinct guest vCPUs, changes available parallelism, scheduling and lock overlap together. A smaller rotation cost would support a dependence on execution topology without identifying a particular cache event. |

The baseline contains a shard RwLock word with 128-byte shard alignment, a separately allocated resident table, and read-mostly store/hash metadata. Without expiration the shard expiry summary is not written. The sweep cursor and durable writer do not participate. Separate shard headers and nonoverlapping address lines can rule out particular false-sharing configurations on a specified line size. They cannot prove that a line transferred, silence cross-core reads of shared metadata, or quantify true/false sharing. Per-key returns and aggregate wall times do not uniquely identify a lock handoff, an eviction or a physical cache-to-cache transfer. The measurements do not define additive percentages for these mechanisms.
