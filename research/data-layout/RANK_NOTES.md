# H3: rank-addressed native payload pages

## Actual representation

`RankMap<V>` stores a power-of-two boxed page directory. A page contains a 64-bit occupancy bitmap, a dense `Vec<u32>` of group starts, and a dense `Vec<Entry<V>>` of native `(residue, value)` entries. The value has no `Clone`, `Default`, serialization or per-entry allocation requirement. Payload-owned allocations, such as a `Box<[u8]>`, remain owned by the value and are not copied by the dictionary.

Let `h = mix(key)` be the exact 64-bit permutation and let the page count be `2^p`:

- `page = h mod 2^p`;
- `group = (h >> p) mod 64`;
- `residue = h >> (p + 6)`.

`popcount(occupied & ((1 << group) - 1))` selects the group's descriptor. Its start and the next descriptor (or the entry count) define a contiguous range, ordered by residue. A read binary-searches that range and borrows the value directly.

This is an integer-key component experiment. It has no TTL, locking, transactions, persistence, keyed collision protection or generic-key equality implementation. Its use of rank, blocking and dense vectors is established territory; it is not presented as a new algorithm.

## Correctness argument

**Exact identity.** The disjoint bit fields reconstruct `h = (residue << (p + 6)) | (group << p) | page`. Two records in the same page/group have equal residue if and only if their mapped identities agree. Since `mix` is bijective, equality of mapped identities is equality of original keys. There is no probabilistic fingerprint acceptance.

**Directory invariant.** The set bits of `occupied`, in ascending order, correspond one-to-one with `starts`. Every descriptor begins a nonempty group, descriptor offsets strictly increase, the first start is zero, and the last range ends at `entries.len()`. Entries within each range have strictly increasing residues.

**Insertion.** An existing residue replaces exactly one value without changing layout or length. A new residue is inserted at its binary-search position. All later group starts increase by one. If its group was absent, one descriptor is inserted at bitmap rank and that group bit becomes set. Thus every former range and the new group remain correctly delimited.

**Deletion.** The exact match is removed, and later group starts decrease by one. If it was the group's sole entry, its descriptor and bit are removed together. The remaining descriptors still correspond to exactly the nonempty groups.

**Growth.** Old page index, group bit and residue reconstruct each mapped identity. Each owned entry is moved once into its new page, temporarily storing `h >> new_p` in the residue field. Each page is sorted by `(new_group, new_residue)`; a scan rebuilds its bitmap/start descriptors and removes the temporary group bits from residues. No original key, value clone or inverse hashing is needed. The number of entries is unchanged. Old and new page arrays coexist during rebuilding, so peak allocation exceeds steady-state allocation.

**Borrowing and ownership.** Reads return `&V` tied to `&self`; mutation requires `&mut self`. Safe Rust therefore prevents a live borrow from coexisting with a growth or shifting mutation. Replacements/removals return the owned previous value, and entries remaining in the map are dropped once when it is dropped. Internal relocation of a `Box`/`Vec` header does not relocate its underlying payload allocation.

## Cost model and limits

For `m` entries in a page, `g <= 64` nonempty groups and `r` entries in the selected group:

| Operation | Work |
|---|---|
| Read | constant page/rank work plus `O(log r)` residue comparisons |
| Replace | same search plus one native-value swap |
| New insert | search plus up to `O(m)` entry moves and `O(g)` descriptor updates |
| Remove | search plus up to `O(m)` entry moves and `O(g)` descriptor updates |
| Global growth | `O(n + sum(m_i log m_i))` using page-local sorting |

There is no worst-case page-length bound: an adversary can choose arbitrarily many keys whose mapped page/group bits agree. Consequently insertion/removal is `O(n)` and lookup `O(log n)` in the worst case. Average entries per page are capped by a global threshold of 64 before growth; this does not cap any particular page. A page's 32-bit descriptor format has an explicit checked offset limit.

The prototype retains vector capacities after deletions and does not shrink the page directory. `reserved_bytes()` sums the map object, exact page-array bytes, `starts.capacity() * size_of::<u32>()` and `entries.capacity() * size_of::<Entry<V>>()`. It excludes allocator rounding/metadata, process RSS and allocations owned by `V`. It reports actual capacities, not the optimistic live-entry byte count.

The small directory saves per-record pointer storage but creates dependent access to a page's group offsets and entry backing allocation. Dense mutation has a movement cost proportional to native entry size. Both are hypotheses to measure rather than cache-miss claims; hardware performance counters are not available in this environment.

## Tests

The implementation includes:

- 100,000 deterministic mixed operations compared with `BTreeMap`, with zero/max/high-bit keys and repeated growth;
- all 64 logical groups and multiple exact collisions per group, including deletion of every descriptor;
- adversarial mapped keys sharing the low 20 bits across all tested resize levels;
- replacement at a growth threshold without unnecessary expansion;
- a non-`Clone` native payload with drop counting, verifying exact ownership transfer and an unchanged heap-payload address through growth.

Invariant checks validate bitmap/descriptor cardinality, nonempty ordered ranges, strictly sorted residues and total entry count. These checks run in tests only.
