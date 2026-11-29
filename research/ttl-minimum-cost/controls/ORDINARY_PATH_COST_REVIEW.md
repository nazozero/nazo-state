# Independent source review: ordinary-path TTL costs

> Historical C1 source binding. Final production code restores every old F7 line; see [final adoption review](../ADOPTION_REVIEW.md). Timing claims are subject to [coordination limits](../COORDINATION.md).

Reviewer: TTL controls subagent, separate from the production patch author.
Compared with F round-seven source
`ac8f72426d1563c524b933df5c50b9980f461033`.

Reviewed current source SHA-256:

- `src/store.rs`: `904a3bc1e98c6d9103af3ba0db15ada829f303e509dc4c4e5b7dbef40a464b61`
- `src/durable.rs`: `9dd8eb91a2ff6dbd866a5a4ba61ce16dc73333606c6b62bfc296a6856e10f63a`

These identities describe the reviewed source, not an independently measured
binary. Later source edits require a delta review before carrying this finding
forward.

## Finding

The patch adds no resident field, per-shard field, global timer registry, expiry
queue, reference count, lock, shared counter or background worker. `Record`,
`Table`, `Shard`, `Store` and `PreparedRead` retain their F7 fields and alignment.
`Record::live`, ordinary borrowed read/prepared read, `prepare_read`, `mutate`
and owning remove retain their existing implementations. Ordinary read and
single-key untimed mutation therefore do not acquire a new algorithmic TTL
operation. The metadata-only API is a separate method and is paid only when
called.

The patch's lazy `Option<Instant>` and `Option<(SystemTime, Instant)>` are local
operation state. They are not published into the store or written by readers to
shared memory. Their generated register/stack/control-flow cost still needs the
root's actual ELF and full-path measurements: unchanged source work is not a
guarantee of identical code placement or identical timing.

## Minimum-cost accounting

Counts below concern explicit library-level clock acquisitions in the affected
method, excluding user callbacks, hashing/equality/destructors, and the
persistence worker's own timing. They are code facts, not measured speedups.

| Path | F7 clock/coordination work | Reviewed patch | Required work retained |
|---|---|---|---|
| Ordinary no-TTL read/prepared read | No `Instant::now` | Unchanged | Hash if ordinary query, shard admission, exact key match, existing optional-deadline branch, borrowed callback |
| Ordinary no-TTL single-key put/update/remove | No liveness clock for a permanent resident | Unchanged | Existing write guard, exact lookup, native publication/ownership and Drop semantics |
| Transaction whose declared residents all have no TTL or are absent | One unconditional `Instant::now` | Zero; local observation remains `None` | All declared locks, exact lookup, one callback, atomic publication and existing retirement work |
| Transaction with one or more resident TTLs | One common `Instant::now` | One common sample on the first actual deadline | Exact exclusive comparison of every TTL against that same sample, taken after all locks |
| Empty-budget sweep | Cursor RMW plus one clock/encoding | Immediate default stats; no cursor or clock access | Zero visited positions |
| Full sweep, every summary `NO_EXPIRY` | Cursor RMW plus one clock/encoding and all summary loads | Cursor load plus all summary loads; no clock/encoding | Every requested shard position remains visited; no shard lock needed |
| Partial sweep, every visited summary `NO_EXPIRY` | Cursor RMW plus one clock/encoding and visited summary loads | Existing cursor RMW and summary loads; no clock/encoding | Budget/cursor rotation and concurrent summary observation |
| Sweep with a finite summary | One shared clock/encoding | One shared pair, initialized at first finite summary | Due-shard exclusive lock, under-lock gate recheck, exact full scan, conservative repair, synchronous Drop outside lock |
| Durable untimed Put or Delete encoding | One wall-clock and one monotonic-clock acquisition even with no deadline | Zero timestamp pair acquisitions | Existing complete operation serialization, journal append/sync, publication ordering and health checks |
| Durable transaction encoding containing TTL Put(s) | One shared wall/monotonic pair | One shared pair on the first TTL Put | Same pair used for all encoded TTLs; expired writes encode Delete |
| New volatile `set_expiration` on a live permanent entry | No directly equivalent native non-Clone API | No liveness clock; only deadline/gate metadata changes | Hash, existing shard lock, exact lookup; future TTL lowering published under that lock |
| New volatile `set_expiration` on a live timed entry | Prior Put path reconstructed/replaced V | One liveness clock; native V neither copied, allocated, serialized, moved nor destroyed | No resurrection of an expired resident; shorten/extend/cancel remain exact |
| New durable `set_expiration` | Prior complete Put required an owned replacement | Borrows existing V, but still serializes a **complete** synced Put before metadata publication | No TTL-only recovery delta; old expired-incarnation loss remains impossible under the inherited replay scheme |

The last two rows concern a new explicit API; they do not imply a speedup of
unchanged callers. Durable cancellation of a currently timed record still needs
the record-liveness clock even though encoding a no-deadline Put no longer needs
a wall/monotonic conversion pair.

## Safety and semantic boundaries

**Transaction observation:** all declared shards are already write-locked before
the first optional clock sample. Permanent and absent records are independent of
that instant. Thus mixed timed/untimed entries admit the same one-observation
interpretation as before. Moving the sample past exact lookup may change which
side of a deadline a borderline operation observes, but it remains a point
inside the same fully protected operation. This does not weaken exclusive TTL.

**Cursor update:** a full pass adds `shard_count` to the old cursor, which changes
no subsequent position modulo a power-of-two shard count. Replacing only that
RMW with a relaxed load preserves rotation of partial passes, including wrapping
addition. A full pass still visits every shard. The raw private integer changes;
there is no exposed guarantee requiring its old high bits.

**Summary repair:** the patch retains per-shard exclusive exclusion during both
publication and upward repair. It does not add the unsafe value-only global CAS
repair from Issue #12. `NO_EXPIRY` can only justify a speculative skip under the
existing concurrent sweep contract; ordinary reads still enforce exact TTL.
No new promise of a globally atomic sweep snapshot or immediate background
reclamation is made.

**Metadata mutation:** the new method checks current liveness while holding the
existing write guard. Durable `before_publish` finishes successfully before the
summary or record deadline changes. An error preserves the value, deadline and
gate. The complete Put encoding deliberately keeps serialization/WAL costs:
replaying a tiny renewal delta after dropping an older expired value would be
incorrect without a new recovery model.

## Adoption interpretation

This source review found no new shared-write or resident-space tax on ordinary
no-TTL reads. It confirms deleted work in no-TTL transactions, maintenance and
durable encoding. It does **not** establish net throughput, CPU, memory or
P95/P99/P99.9 improvement, or justify default integration if the complete-path
campaign regresses. The mature index controls remain research-only and must not
be silently introduced into production to preserve a favorable sparse-expiry
component ratio.
