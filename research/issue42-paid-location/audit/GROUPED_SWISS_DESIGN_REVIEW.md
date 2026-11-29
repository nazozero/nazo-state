# Design review: grouped native Swiss control

Date: 2026-11-29. Reviewer: independent theory/source reviewer. This reviews the
proposed design and the actual local hashbrown 0.17.2 safe API source; it is not
an implementation acceptance or execution receipt. The user's objective is the
lowest required computation and best complete-path performance. No originality
condition or additional ownership framework is imposed.

## Verdict

The design is correct in principle and is an appropriate strong conventional
control, provided the membership, hash projection, reservation and hint
obligations below are met. It directly addresses a weakness of the four-owner
control: retaining a custom linear probe/filter path can cost more than the
owner indirection it removes. The proposal uses mature Swiss filtering while
retaining sparse expiry at a coarser, explicitly logical partition.

## 1. Gate meaning must be logical hash-group membership

For a fixed power-of-two group count G in one guarded shard, define
`p_G(h)=h & (G-1)`. Let `S_g` contain precisely the resident records whose
cached full hash maps to g. The leaf HashTable's physical bucket permutation
is a bijection between `S_g` and its occupied buckets. Its internal reserve,
rehash and tombstone cleanup change that bijection but not `S_g`.

Therefore any gate `L_g <= min_{r in S_g} phi(deadline(r))` remains valid under
internal native bucket movement, with no per-bucket gate notification. This
is a consequence of membership invariance, not an assumption that hidden
relocation is universally harmless. The parent's hidden-relocation counterexample
applies when a record crosses the **certificate's** membership boundary. Here
that boundary surrounds the entire leaf table.

Insert/replacement/renewal lower the actual logical group's gate as needed;
pure removal preserves a conservative gate. Native sweep restores the exact
surviving bound. When G changes, membership itself changes: allocate fresh groups
with gate M, drain each actual resident once, route its original full hash under
the new G, and fold its actual native deadline at the destination. The full
cross-group transfer occurs under the shard write guard. No borrow remains
admitted across that movement.

A fixed target of roughly 64 residents per group is an average occupancy choice,
not a hard bound. Arbitrary full-hash collisions can put all shard residents in
one leaf table. The implementation must handle this with normal leaf growth;
it cannot promise that a due group examines at most 64 records.

## 2. Hash reuse must preserve the leaf's actual control entropy

One full hash can serve shard selection, logical group selection, local probing,
and exact cached-hash validation. This avoids rehashing the full native key but
does not remove group address calculation or the leaf header/control load.

For the admitted 64-bit target, hashbrown 0.17.2 `Tag::full` takes the **top seven
bits** of the supplied leaf hash; H1 uses its low native-width bits. If the low g
original bits already choose the logical group, supplying the original hash
unchanged fixes those low bits inside a group and clusters its H1 starts.
However, merely using `h >> g` fills high bits with zero and degrades H2. Rotating
right by g moves the group-fixed low bits into H2 and also degrades it.

A simple 64-bit target construction is:

```
TAG = 0x7f_u64 << 57;
leaf_hash(h,g) = ((h >> g) & !TAG) | (h & TAG);
```

It places post-group bits at the local H1 low end while preserving the original
H2 bits. This is a performance construction, not an injective new hash. The full
cached h and exact Eq remain authoritative. For independent low local H1 bits
and H2 under a uniform original hash, the *used* H1 positions must not overlap
the original H2 or shard/group-conditioned bits; the admitted sizes must record
that domain. Adversarial hash correctness does not rely on this uniformity.

On a 32-bit target, the actual tag source uses bits 25..31 rather than 57..63;
a portable variant must derive the mask from the inspected implementation or
explicitly limit the measured projection to the 64-bit target. The shift count
must stay below 64. Every insertion, lookup and rehash hasher closure must use
the same current projection. Mixing old/new g during group-count growth is a
correctness error, even if full Eq could otherwise reject collisions.

## 3. Safe bucket indices are candidates, never stable identities

The inspected 0.17.2 source provides public safe `find_bucket_index`,
`get_bucket`, `get_bucket_mut`, `get_bucket_entry`, `insert_unique`, `reserve`,
`drain` and `extract_if`. `get_bucket` returns None for a vacant or out-of-range
index. Its documentation explicitly warns that any growth, addition or removal
can make an old bucket index designate another entry or no entry.

That is compatible with the existing current-key hint contract if every use
acquires the new guard and checks bounds, occupancy, cached **full** hash and
exact Key before native TTL. A failed hint invokes ordinary lookup. No negative
result is cached. Transaction apply similarly resolves every old coordinate
after reservation and earlier staged changes.

The old four-slot encoding `4*group+slot+1` is invalid for variable-sized leaf
tables. Packing `(group,bucket)` into one word by `bucket*G+group+1` also lacks the
old allocation proof: one large hot leaf and many small leaves can make
`G*max_bucket` huge although the sum of actual capacities is representable.

A minimal one-word prepared hint can store only `bucket+1`. The prepared object
already retains the full hash, so its current group is derived from that hash
and the current group count on each use. After any outer or inner resize the
same full validation/fallback applies. Since Record is nonzero-sized and local
allocations are bounded, the bucket+1 arithmetic has a separate direct proof.
The change adds a current group computation; it must be timed rather than
hidden as a free stable coordinate. A tuple is also correct if no equal-width
claim is made for it.

## 4. Reserve leaf capacities before durable publication

The current shared store interface calls `map.reserve(total_new_records)` once
per shard before its synchronous WAL commit. For a single flat table that can
reserve enough for all insertions. A grouped map cannot generally know which
leaf tables need capacity from that **total alone**.

Reserving `total` in every leaf is wasteful and is not the minimum implementation.
Reserving one repeatedly without accounting for pending insertions also fails
when several future entries share a leaf: their current lengths do not yet grow.

The store already knows the declared hashes, missing physical locations, and
staged Put changes after its one callback. The minimal correct preparation is:

1. Complete any needed outer group-count growth using the shard's total count.
2. Count the actual new arrivals to each resulting logical group from those
   declared hashes; reserve the exact additional count for each touched leaf.
3. Commit the WAL using the unchanged logical-origin rules.
4. Revalidate each staged key's old coordinate and publish all changes while
   the same shard guards remain held.

The aggregation, temporary support and leaf hash closure are paid. O(N) or
O(N^2) work over a small declared transaction footprint may be simpler than
introducing another permanent index. A single missing-key mutation can reserve
its selected leaf directly. Known replacements need no extra resident capacity.
Physical reservation may move records before a codec failure; logical rollback
still holds because the native value-address contract is guard-scoped.

## 5. Complete sweep without changing native destruction behavior

For a due logical group, a fully exhausted `HashTable::extract_if` is a suitable
safe primitive. Its predicate examines each native deadline, returns true for
due records, and accumulates the exact future minimum for survivors. Collect
removed Records into the existing retirement batch and destroy them after the
shard guard is released. Early iterator termination retains unvisited records,
so the complete sweep must exhaust it before claiming all due records removed.

Using `retain` directly destroys removed values under the table guard, changing
the inherited destruction placement and potentially its contention behavior.
Precollecting raw bucket indices and then assuming removals cannot invalidate
later indices also uses a stronger promise than the public safe API documents.
`extract_if` avoids both assumptions.

Opaque internal bucket movement is safe for this gate precisely because the
whole leaf shares one logical membership boundary. It still needs guard-based
native lifetime protection and cannot turn numeric bucket indices into borrows.

## 6. The complete cost ledger and first useful checks

Ordinary direct reads should prefer `HashTable::find` returning `&Record` within
`map.find_record(hash,key)`. Forcing them through `find_bucket_index -> get_bucket`
can add a pointer/index conversion and repeated bucket-control/bounds check.
Coordinate lookup remains appropriate for prepared and transaction paths.
Actual ELF inspection must decide which duplicate work survives optimization.

Costs that are easy to miss:

- One leaf table/control allocation per active logical group, group descriptor
  storage, empty-group overhead and capacity rounding under skewed occupancy.
- An extra dependent group-header/leaf-pointer load versus Baseline's direct
  shard table, plus leaf-hash extraction and any resulting filter bias.
- Sparse expiry scans fewer gate words but scans larger due membership sets;
  dense expiry and adversarial same-hash cohorts can reverse the tradeoff.
- Local Swiss rehash moves large native records even though it needs no gate
  repair; full growth, removal, destruction and retained bucket capacity remain
  part of the comparison.
- `HashTable::capacity()` is usable entry capacity, whereas `num_buckets()` is
  physical bucket count. Neither multiplied by size_of(Record) is an allocator
  usable-byte or total RSS measurement; controls, alignment and allocator slack
  must be separated.
- Transaction reservation/grouping and post-growth coordinate fallbacks must be
  charged, not included only in setup.

Targeted new correctness checks should cover identical full hashes into one
leaf, differing hash bits that split under a new group count, stale prepared
buckets after both inner and outer growth, transaction inserts concentrated in
one leaf, exact TTL equality/renewal and native owned-return/drop counts. The
existing strong native/durable tests should be adapted honestly; their previous
execution does not validate this new representation.

## Source scope

Primary local source inspected: hashbrown **0.17.2** registry source, `src/table.rs`
and `src/control/tag.rs`, plus Cargo package metadata. The API contract and tag
selection above come from that exact version, not inferred behavior from another
hash-map implementation. The actual implemented candidate, if produced, needs a
separate source-bound review and a frozen same-build experiment.
