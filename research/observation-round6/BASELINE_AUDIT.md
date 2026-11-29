# Frozen Baseline: preserve paths that already eliminate unnecessary work

Scope: source-level audit of `src/store.rs` inherited unchanged from
`306d40af3cbf2fa591ddc7735064078ce2000903`. This note does not introduce a
production patch or infer individual costs by subtracting different timings.

## Existing choices that the new objective supports

1. `Table.entries` is `HashTable<Record<K,V>>`; `Record` stores K and V inline.
   The production Baseline has not imposed a Box/Arc on every native value.
   This round's correction removes an unnecessary assumption from the research
   comparison, not a discovered mandatory Box in production.
2. `Record::live()` calls `Instant::now()` only inside the `Some(deadline)`
   branch. `PreparedRead::read` applies it only to a found record. Untimed
   records and negative lookups do not require a clock read on this path.
3. `PreparedRead` caches the query hash and its shard, without caching its
   value or bucket location. It eliminates repeated key hashing for an
   explicitly repeated stable query while still performing current lookup and
   deadline checks. Capacity changes do not invalidate a cached bucket index
   because no such index is stored.
4. The record's cached hash is reused by rehash callbacks. C2 long-key evidence
   shows a reason to keep this generic capability; short-key measurements do
   not justify globally removing it.
5. Read/write locks cover the affected shard; value lifetimes are guarded by
   the callback's lock scope. Retired values/keys are generally dropped after
   releasing the relevant guards. Removing this protection because a bare
   sequential map is faster would change the actual contract.

## Costs that remain explicit

`Store::read` still hashes/routes a new query and takes a read lock. Calling
`prepare_read` once can remove repeated hashing for the supported repeated-key
case, but ordinary arbitrary-query latency cannot be relabeled as that result.
This round did not time a prepared-read workload.

An absent `mutate` first finds absence, then uses `insert_unique`; transactions
can find an entry again when applying changes. These are concrete source paths
for a future narrowly scoped ablation. They are not automatically redundant:
the callback/publication contract, possible intervening rehash or deletion,
and the lifetime of any borrowed `Entry` must still hold. A maintained Locator
or a wholesale data-structure replacement is not justified by spotting two
calls. No speedup is claimed and no speculative optimization is committed.

Exact TTL, per-shard synchronization, atomic updates/transactions and durable
publication are engine requirements when requested. The bare dictionary
comparison identifies a simpler ordinary storage contract; it does not
measure or waive these engine semantics.

## Decision

Retain the existing mature inline table, conditional clock access, exact
collision handling and store-bound prepared query design as the baseline for
future work. Optimize a measured repeated computation or memory dependency
under unchanged semantics before considering a larger replacement. There is
no evidence in this round requiring production adoption of the colored arena,
pointer permutation or a unified TTL/publication index.
