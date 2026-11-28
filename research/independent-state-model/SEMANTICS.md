# Baseline contract and initial physical-cost inventory

All source references in this document refer to fixed baseline
`306d40af3cbf2fa591ddc7735064078ce2000903`, not a moving branch. See
[`../../docs/semantics.md`](../../docs/semantics.md) and
[`../../src/store.rs`](../../src/store.rs).

## Required observable behavior

| Property | Contract | Cost that must be accounted for |
|---|---|---|
| Key identity | arbitrary lawful native Rust `Hash + Eq`, borrowed queries | exact equality after hash discrimination; no fingerprint-only answers |
| Read | linearizable; callback borrows `&V`; reference cannot escape | valid lifetime throughout arbitrary callback, including a descheduled reader |
| Update | `FnOnce`, exactly one callback invocation; immutable old value; staged replacement | cannot rerun user code after optimistic validation failure |
| Panic | callback panic publishes none of its staged changes | construction and publication must remain distinct |
| Transaction | declared distinct keys; one isolated observation; all changes publish atomically | interaction with ordinary operations, duplicate rejection, multi-location visibility |
| TTL | exclusive monotonic deadline, evaluated after protection | an expired value is absent even if no maintenance has run |
| Renewal | cleanup cannot erase a replacement/renewal | identity/version/protection must relate removal to the observed state |
| Reclamation | a borrowed native value cannot be destroyed while in use | reader protection, retained versions or constrained writer progress |
| Durability | complete transaction synced before publication and successful acknowledgement | equivalent synchronous persistence, failure poisoning and crash recovery |

Interior mutability, external callback side effects, reentrant callbacks and
panicking `Hash`/`Eq`/destructors are outside the baseline rollback guarantee.
The proposed experiments must not silently add `Clone`, `Copy`, immutability,
bounded callback duration or a trusted-key assumption to general claims.

## Source observations, not claims of optimality

- `PreparedRead::read`: shard shared lock, exact hash-table probe/equality,
  optional monotonic time query, borrowed callback. `Store::read` additionally
  hashes the query. Prepared reads retain no location.
- `Store::mutate`: one affected-shard exclusive lock, a bucket search, exactly
  one callback, optional persistence hook, in-place replacement/publication.
- `Store::transact`: hashes and duplicate checks, ordered distinct shard locks,
  one timestamp, read probes, one callback, optional durable commit, publication
  probes again because earlier structural edits may invalidate bucket locations.
- `Store::sweep`: conservative minimum deadline per shard, scan only a due
  shard, logical expiry checked independently on access. Renewal may leave an
  early bound; sparse expiry can cause a much larger scan than the removal set.
- Native entries reside inline in a `hashbrown::HashTable`; protected callbacks
  avoid payload copies and per-read reference-count increments. Shard locks
  still write shared synchronization state on a read.

## Initial candidate dimensions, not selected techniques

Read lifetime vs invisible readers; exact-time decisions vs clock information;
key identity vs repeated discovery; arbitrary callback semantics vs speculative
execution; deadline information vs maintenance work; sync visibility vs durable
ordering. Existing technologies are comparison points, not prescribed designs.
