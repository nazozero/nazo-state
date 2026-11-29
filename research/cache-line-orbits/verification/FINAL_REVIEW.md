# Final source and semantics review

Date: 2026-11-29. Scope: the sequential research maps, overflow guard, native
ownership, packed metadata, and the dense/compact/query-local cell paths.
This is a source review and a small independent symbolic check. It is not
a production certification, weak-memory proof, Miri run, or external review.

Reviewer disclosure: this reviewer wrote the initial `WordMap` implementation
and `METRIC_MOVES.md`. The WordMap portion is consequently an author re-review;
the root map and new decoder arguments were reconstructed independently from
their source and tables. Other team members separately reviewed the metric
proofs. No stronger independence claim is intended.

## Decision and concrete findings

No unresolved correctness defect was found in the reviewed sequential
operation paths under ordinary `Hash`/`Eq`/`Borrow` consistency and nonpanicking
destructors. The following two important defects/limitations were explicitly
tracked rather than hidden by a passing workload:

1. **Full-cycle termination is necessary.** Deletion and later insertion can
   make every overflow count positive even below full physical capacity.
   Therefore a zero continuation flag cannot be the only negative-query
   termination condition. The reviewed `LineMap::hash_slot`,
   `LineMap::get_hashed`, and `WordMap::key_slot` all remember their start and
   stop after one directory cycle. The regression fixtures in `tests.rs`
   construct this case. Negative queries and missing-key deletion terminate;
   they may still scan the complete directory. This guard fixes correctness,
   not worst-case lookup complexity.
2. **Generic reserve arithmetic was corrected during review.** Initially,
   `self.fibres + additional` could wrap in an optimized build, silently
   violating a large `reserve` request. This was reported to the root agent.
   The reviewed source uses `checked_add` and checked power-of-two rounding
   before mutation. WordMap already used checked arithmetic. Its growth
   behavior is not justified by unchecked overflow.

The new WordMap decoder selectors have distinct end-to-end differential
test instantiations in source. This reviewer did not compile or execute the
final Rust suite while the primary hardware measurements were running.
Final execution status must come from the checkpoint's actual test/Clippy
receipt, not be inferred from this document's source approval.

## Exact keys and arbitrary hash collisions

`OrbitMap` stores a 63-bit residue in a descriptor and encodes the missing
hash bit in physical arrangement. The native allocation retains the complete
K and V. The read path checks all matching-residue descriptors and then
compares the complete borrowed key in each collision chain. The omitted bit
is not used as an approximate identity test. Inserts use exact full-hash
fibre lookup and full-key equality before replacement.

`ExplicitMap` retains the full hash, with the same complete-key check.
`ResidueMap` deliberately merges two full hashes sharing the 63-bit residue
into one exact-key fibre. Its home function depends only on that residue,
so reconstructing an arbitrary low hash bit during growth does not change
the probe route. Its metadata bit is masked in residue comparisons. This
strong control is valid precisely because full keys remain in the nodes.

`WordMap` has a different contract: the complete u64 key exists only in the
cell. Its pair `(key >> 1, key & 1)` is a bijection on all u64 keys, including
0, `u64::MAX`, and both keys sharing one residue. It must recover and check
the omitted bit. A routing hash collision cannot merge identities: descriptor
lookup compares the exact decoded word. The heap owns only V.

The usual consistency requirements remain: an equal key must hash equally,
borrowed-key hashing/equality must agree with the owned key, and resident
keys may not be mutated through interior state so as to change their
identity. `get_hashed` explicitly requires the caller's supplied hash to
come from the map's builder. No behavior beyond that diagnostic precondition
is claimed.

## Ownership, addresses, deletion, and normal drop

Both tiers move owning `Box` handles rather than copying K or V. Cell plans
take a handle from a source and put it in a certified vacancy. The generated
plans retain each survivor once and move at most two survivors, each at most
once, in this four-slot local controller. Exact returns use the originally deleted
handle. Rebuilds move descriptors/boxes; replacing a live value uses
`mem::replace` on the existing allocation, preserving that allocation's
address. These statements concern surviving object addresses; removal
invalidates the removed object's borrow as required by Rust's API.

Generic collision deletion has two distinct cases. A sole node removes the
descriptor and decrements its crossed-boundary obligations. Removing from a
longer chain unlinks exactly the named node while retaining the nonempty
fibre and its one set of obligations. Removing a chain head changes which
Box the descriptor owns, but does not relocate the surviving allocation.
The normal map destructor detaches `next` before dropping each node, avoiding
recursive destruction of an adversarially long hash chain.

No Clone bound or payload duplication is introduced. Existing differential
fixtures check addresses and drop counts, including collision-heavy input.
Zero-size WordMap V has zero payload allocation bytes and is not counted as
a physical Box allocation in `WriteWork`. Allocator overhead and allocation
fragmentation are absent from the requested-payload footprint, so those
fields must not be reported as measured RSS/PSS.

Panicking user destructors are outside the strong rollback statements. A
destructor can panic after a completed replacement/removal, or during normal
drop; this source review does not promise transactional recovery from such
callbacks. Nor does stable allocation address authorize retaining a Rust
reference across a conflicting mutable borrow.

## Overflow obligations and dynamic capacity

For every descriptor, each crossed boundary from its routing home to its
current cell contributes exactly one to that boundary's counter. A fibre
with many colliding keys contributes one descriptor obligation, not one per
node. Inserting into the first cell with space increments the boundaries
actually crossed. Removing the descriptor decrements the same route. Rebuild
starts with zero counters and reconstructs each route from the retained key
or cached hash. `validate` recomputes those counts from scratch.

Placement has no full-cycle rejection because the growth invariant leaves
physical vacancies: capacity is advertised at three descriptors per
four-slot cell, and reserve occurs before an absent descriptor is added.
This invariant, rather than the presence of a zero overflow flag, justifies
placement termination. The negative-query guard remains necessary even
when the directory has vacancies.

Growth and shrink can move every descriptor. The local two-transfer bound
is never a bound on an entire rebuild. WordMap must recompute route hashes
because the cell stores the exact key rather than the cached hash. It
collects all resident hashes before replacing cells, stages replacement
storage, and then consumes old entries in the same physical order as the
hash collection. The temporary hash vector is an additional 8N-byte cost
on this target. Generic maps reuse retained hashes and perform no user
hashing after owners are detached.

## Packed flags and empty residue contents

Packed cells reserve bit 63 of residue word zero for continuation. Every
packed residue read masks that bit, and actual residues are restricted to
63 bits. `set_residue` preserves the independent flag in word zero, clears
it from other words, and the owning maps refresh it from the exact overflow
counter after changes. The explicit-word control has no reserved bit and
reads the separate counter instead.

`ResidueMap` uses an unpacked cell container but applies its own 63-bit mask
and flag refresh at every raw descriptor write. It does not pass these
arbitrary explicit placements through an orbit decoder. This distinction
is necessary: the false template parameter alone does not encode a legal
orbit placement.

The dense decoder includes comparisons against empty slots and relies on
their low residue bits being zero. Constructors and both dense/compact move
executors still clear the emptied source residue. Compact mutations do not
silently relax that invariant, so dense and compact APIs can be mixed.
`into_entries` decodes all homes before taking any slot, so transient
half-consumed occupancy is never decoded.

The compact/query-local **read** methods independently tolerate arbitrary
empty residue bytes. This stronger read property does not prove that a
caller may mutate private fields to garbage and subsequently use the dense
mutation API. Public maps expose no such field mutation.

## Compact and query-local decoder review

The compact table separates all 16 occupancy strata and indexes only
comparisons between live slots. The reviewed constant offsets are

    [0,1,2,3,6,7,10,13,40,41,44,47,74,77,104,131].

Each stratum contains `3^(k*(k-1)/2)` entries, totaling 860 u16 entries.
The handwritten Rust match arms use the same lexicographic live-pair order
as the independently generated table. A successful decode returns the same
family state index and home bits as the dense representation. Dense and
compact insert/remove variants share the same plan executor; only decoding
changes. Owned iteration captures all home bits before taking owners.

Query-local lookup first requires exactly one residue match, then checks
that every other live residue is distinct. Together those conditions imply
that all live residues are distinct. The occupancy/query-slot pair selects
one 64-bit plane; six less-than comparisons select a bit. All completions
of comparisons involving empty slots carry the same answer. Shift counts
are in 0..63 and table indexes in 0..63. Any repeated live residue takes the
general compact decoder, retaining complete equality information.

The repeated-residue fallback is necessary. The family states
`[0,5,3,-1]` and `[1,3,2,-1]` have the same occupancy 7, less-than signature
3, and queried-residue-zero match mask 1, yet require different home bits.
Testing only that the query itself is unique would therefore be incorrect.

The reviewer independently checked, without importing the table generator:

- all 79 family rows against compact offsets, state IDs, and home bits;
- 920 occupied-target/don't-care plane assignments;
- 16,384 finite occupancy/residue/query guard cases, confirming that the
  fast-path guard implies all live residues are distinct.

These small checks were run read-only during hardware measurement. The
separate `orbit_verification.json` additionally reports 273 physical states,
2,457 concrete label/empty-garbage tuples, 24,570 queries per new read
candidate, and four intentionally corrupted controls. Its Rust literal
binding was inspected. Finite checks and source reasoning do not establish
a new memory model or world-first decoding method.

## Panic scope, TTL, and concurrency boundaries

Incoming hashing and key equality happen before corresponding logical
mutation. WordMap explicitly stages all rehash calls before ownership
movement. Its hashing-panic fixture triggers after three successful resident
hashes; checking only a panic on the first hash would not detect interleaved
rehash-and-move loss. A user Hasher whose own internal state changes during
a panic must still be restored to a consistent hashing contract before the
map can be queried; the map cannot roll back hidden hasher state.

`LineMap::update` invokes its FnOnce closure once, on a borrowed lookup
result, before changing value, deadline, descriptor, or length. A closure
panic leaves those map-owned fields unchanged. The guarantee does not undo
external side effects or interior mutation performed by that closure.

Generic maps implement lazy deadline visibility: reads check the clock only
when a deadline is present; expired replacement/removal returns no logical
old value. Resident length includes expired records. There is no scheduled
expiry index or bounded reclamation claim. WordMap has no TTL API.

All underlying map mutation requires exclusive access. The RwLock fixture
can serialize users and retain a borrow under its guard; it does not turn
the local representation into a new concurrent publication algorithm. There
is no lock-free read/write, transaction isolation, crash recovery, or durable
sync-before-publication implementation in this research tier.

## Relation to the metric results and their counterexamples

Equal-size stable handles avoid charging a large heap payload as if its
bytes were transported every time a descriptor moves. This representation
choice matches the equal-weight premise of the metric shortcut proofs.
The weighted line and ultrametric counterexamples still rule out extending
those proofs directly to different-size inline native values.

The theorem's fixed number of placement classes is not the numeric residue
`q = key >> 1` used by WordMap. Its bounded metric-optimal global path
theorem does not automatically apply to these hashed probe directories.
Rehash, complete-key routing, allocation, and overflow maintenance remain
separate work. The nearest-K-witness counterexample also prevents describing
a convenient nearby candidate choice as a proven metric-optimal finder.
The present local cell moves and global linear probing make no such claim.

## Reviewed source snapshot

Paths below are relative to `research/cache-line-orbits/`. Subsequent edits
require checking the changed functions again; these hashes are the reviewed
snapshot, not a substitute for the final build receipt.

| File | SHA-256 |
|---|---|
| `prototype/src/lib.rs` | `79360b6993abc5494aa75ffc8a21f1516fca106483bcc61b16914e5edd6baa35` |
| `prototype/src/word_map.rs` | `05478374ef26ad7fe40f8f2e0d0f78c7bae7bfa6adc4aef502c8211e476d4a00` |
| `prototype/src/orbit_cell.rs` | `e51f17db70e83ff53381a92e8543ce3b30595a60c3f0fd7d1f251ba3f14fe1df` |
| `prototype/src/orbit_tables.rs` | `89a93bc0447dff36f11493f5ccc2f93cf835f1e4408d6a1490f32d113a0a5564` |
| `prototype/src/tests.rs` | `1e1d9572ada22943e2e54d7cc52f18ae2ed996266d843aba933f866fc7d5fac9` |
| `verification/orbit_generate.py` | `fce9db3577c1415e17cdcedd07b782395ac5fb0c13d7e41835ffef7e7a5391f9` |
| `verification/orbit_verify.py` | `e0521ab124ddfecd2a96d9cd598fb58b973cee39ac4fcc45978efa5f5a6e89ca` |
| `verification/orbit_verification.json` | `aaf5bed476218be3a8cdd4c9f12428e2da6937a0357b1e28028708d13ac9e57d` |
| `theory/METRIC_MOVES.md` | `e999beafdda40423cbb78200d0d572d3b2cebb55b60520d3d259b5bb70296aea` |
| `results/metric-oracle.json` | `4ad5863e219bd1b27c64830ed044ab1d923dae302cc5134e1050427b16c65a9d` |
