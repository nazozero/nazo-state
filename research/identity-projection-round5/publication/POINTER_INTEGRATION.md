# Native pointer order as one consumable future routing bit

## Scope and fixed controls

This is a sequential integration of the inherited #26/#34 representation
family into the round-five projection map. It is not a native concurrent
publication protocol. `pointer_orbit.rs` owns the finite controller and its
independent family checks; the arguments below explain its composition with
exact lookup, overflow, capacity changes and ownership.

The first five-control campaign was frozen at
`1f792de485078c8c6d20e5fbab398bb5e1830ddf`. This later source adds MODE4 and
MODE5. It also replaces the common header's stored overflow count with a
reserved word usable as MODE5's 24-bit bitmap; `footprint()` and `check()` now
count overflow directly. Historical timings must retain the old source.
The ordinary `get`, tag matching and exact full-key `locate` logic are
unchanged. New-source measurements must compare all controls at this source,
not splice older controls into new candidate rows.

MODE4 uses physical permutations of four native owner pointers to store one
future route bit per record. MODE5 stores those same bits explicitly in the
header. Both have the same 64-byte header, three eight-pointer owner lines,
256-byte tile, node type, overflow representation, capacity policy and
15-bit explicit tag. MODE5 is intentionally a strong control: that header
word already fits in the line. There is no automatic space saving or
cache-line saving from making its bits implicit in this particular layout.

## 1. Exact identities and local closure

Each currently live `Box<Node<K,V>>` has a nonzero unique address. `Node`
contains a `u64` hash even when `K` and `V` are zero-sized. The implementation
obtains the address from `node.as_ref() as *const Node<K,V>` and calls
`.addr()`; it compares these opaque integers and never reconstructs or
dereferences a pointer from them.

Within one quartet, ranking these addresses transports the inherited family
to exact native identities. Given an admitted pointer placement, the
controller decodes one home bit for each occupied slot. It supplies a new
admitted placement after insertion of a fresh live address or removal of one
existing address. The controller's separately verified bound is at most two
survivor transfers per local action. Every transfer moves the owning `Box`
and its header tag together. Thus the complete key/hash/value association is
preserved without reading the native hash or key during the local plan.
The pointee itself never moves.

Six disjoint quartets cover the tile's 24 owner slots. If the tile is not
full, some quartet has a vacancy; admitting an item into the first such
quartet preserves every other quartet and admits all 24 items. The sixfold
product is therefore closed for the unconstrained local placement family.
It does not impose the MODE0/1 regional eligibility restrictions.

Repeated tags and even equal complete hashes do not collapse identities:
the opaque live allocation addresses remain distinct. Sequential allocator
address reuse after completed removal is also valid. The removed identity
is absent from the current quartet before a replacement allocation is
admitted. Concurrent reuse would require a separate lifetime/ABA protocol.

## 2. Information consumption during capacity changes

Let `b` be the current number of low hash bits used to choose a tile. A
refreshed MODE4/5 state is active with explicit tag origin `o=b+1`:

- the implicit permutation or explicit bitmap carries `h[b]`;
- the 15-bit tag carries `h[o..o+15)`;
- the old tile index already supplies `h[0..b)`.

For growth to `c` home bits, where `b<c<=o+15`, the new tile index for a main
record is

```text
old_tile | (home_bit << b)
         | ((tag_payload & ((1 << (c-o)) - 1)) << o).
```

When `c=o`, the final mask is zero. The implementation uses an equivalent
mask from the power-of-two tile count, avoiding a special shift case.
The expression is exactly the low `c` bits of the cached hash. MODE4 decodes
each occupied old quartet before draining any of its owners. MODE5 reads
the stored bitmap. Neither needs the main record's native hash for that
routing step. Both retain the explicit tag unchanged.

After this growth the extra bit is consumed: `hidden_active=false`. The
target representation permits ordinary free placement. Later growth within
the remaining explicit window uses the MODE3 routing formula, without
calling the quartet controller. Lookup has never depended on the hidden
bit, so it is unchanged across this representation transition.

The hidden bit is **routing information**, not a sixteenth query filter bit.
The active query filter has 15 explicit bits. After growth, its conditional
filter width is `15-(c-o)`: the bits already fixed by the new tile address
cannot independently reject candidates. In particular, the first doubling
preserves 15 useful explicit bits, whereas an immediately adjacent retained
tag window spends one. Candidate-census evidence must test this claim under
the declared hash/input distribution; it is not a universal false-positive
probability for arbitrary hashes.

If growth exceeds the available window, every main native hash is read and
the representation is rebuilt with a new origin and active extra bit.
Shrinking and explicit `refresh_projection()` deliberately use this same
paid refill policy for MODE4/5. This simplifies reentry into a legal quartet
family. It is not claimed to be a minimum-cost shrink policy.

Overflow records have no quartet encoding. They always supply their cached
native hash during migration. Their reads remain in the counter totals.
The representation does not provide a constant worst-case bound for an
arbitrarily long complete-hash collision chain.

## 3. Full operation accounting

`Stats::pointer_decodes` counts one logical home decode for each direct
`homes` invocation and one inside each local insertion/removal planner.
It is not a retired-instruction, cache-miss or physical-load count. The
transparent controller scans the fixed 79-row family and performs rank and
candidate calculations; none of that computation is claimed free.

`pointer_moves` counts actual source-to-vacancy survivor transfers applied by
the pointer controller. Each also increments the existing `moved_owners`
once. `moved_owners` excludes placing a requested new record, removing the
requested record, and placing an overflow record promoted into main storage.
`spill_promotions` counts that last operation separately.

The distinction matters for deletion. Removing an active main record can
apply a local removal plan with at most two survivor transfers, then promote
an old overflow record through a separate insertion plan with at most two.
The resulting bound is **four survivor-transfer events plus the promoted
owner's placement**, not two transfers for the entire dictionary deletion.
The two plans can move the same surviving identity. At most three distinct
old main identities inhabit that quartet after deletion; event counts and
distinct-identity counts are not interchangeable.

MODE5 has zero survivor transfers for these actions, but updates its explicit
bit along with tag and owner state. Since its bits share the header line,
MODE4 cannot claim one less written cache line merely by avoiding that word.
This is a deliberate causal control for the implicit representation.

## 4. Query census and native lifetime

`probe_cost(&K)` is a separate read-only diagnostic. It follows the ordinary
lookup's early-success path and counts actual tag-matched main candidates and
overflow nodes visited, with the same cached full-hash and complete-key
checks. It does not add counters or mutable state to `get()`. Native payload
reads, allocator costs and hashing remain part of a complete API benchmark.

The migration counters count explicit algorithmic native-hash reads. They
are not a census of every native-object access in every compilation mode.
For example, `place()` checks `node.next.is_none()` with a debug assertion.
That dereferences the native node in a debug build. The proposed absence of
main-record reads during projected routing concerns the release path with
debug assertions disabled and still requires actual code inspection before
an instruction-level claim; the source counter alone supplies no such claim.

Every structural operation transfers `Box` ownership without cloning `K` or
`V`. Replacement uses `mem::replace` in the existing node. Full arbitrary-key
hashing and equality finish before the physical mutation; rebuilding uses
cached hashes and never invokes user Hash/Eq. Borrowed reads remain protected
by Rust's sequential borrowing discipline. No promise of concurrent guards,
owned extraction under paused readers, or online reclamation follows.

For P integration, pointer ordering adds another atomicity obligation: a
concurrent reader/decoder must observe each pointer together with its tag and
the complete required quartet phase. A stable pointee alone does not make
that compound observation atomic. The validated adaptive-cover theorem in
`COMPATIBILITY.md` still requires both an admitted decoder for every coherent
write prefix and a lifetime-safe cover. This implementation has exclusive
mutation and does not meet those concurrent obligations automatically.

## 5. Independent executed checks

The library suite now contains 14 tests, including the helper's three tests.
It passes with Rust 1.100.0 / Edition 2024. Public-API differential testing
now covers six modes, 24,000 generated operations each (144,000 total), plus
separate collision, native lifetime, panic, growth/shrink and exact mask
tests. Relevant new discriminators include:

- Same explicit tags with alternating hidden bits and distinct native
  identities; a first doubling routes 24 main records from projections and
  charges the one overflow native hash. Six nonempty quartets are decoded
  for MODE4; MODE5 decodes none.
- Inactive delete/reinsert operations do not call the quartet decoder;
  shrink/refill restores a legal active family before new local edits.
- Growth beyond the combined window reads all native hashes and preserves
  value addresses; subsequent drain/reinsert remains valid.
- Deletion with overflow counts both local repairs and the separate
  promotion, preserving every surviving native address.
- Complete-hash collisions and exact destructor tests cover both new modes,
  rather than assuming that unique tags distinguish records.

These are correctness and accounting checks. No performance result is
asserted by this document. The root experiment runner binds final source,
compiler, binary and measurement artifacts separately.

### Independent integration review

The separate `math_review` agent read the implementation and this argument.
It checked the active/inactive origin invariant, decoding before owner drain,
multi-doubling route formula, shrink/refill entry, owner/tag movement,
explicit-bit clearing and overflow-promotion accounting, and reported no
correctness defect. Its requested debug-build access qualification is included
above. This is agent cross-review, not external human peer review.

Ordinary growth from an empty map consumes the first hidden bit with at most
24 local main records. Such a trace cannot demonstrate a large working-set
split advantage. A preallocated population followed by exactly one doubling
is a separate necessary experiment for that question; complete construction
and deletion costs must still be reported.
