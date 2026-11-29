# Independent C3 representation and complete-store review

This review is independent of the single-witness/packed controller author and
of the complete-store implementation author. It concerns the C3 extension of
the C2 checkpoint `1c6d5bbc66a0bb1482bedf519e1158a3abc4f5b5`.
The controller author's finite transition checks remain separate evidence;
the whole-store tests below were independently authored against a logical
map and the public Store API. No hardware measurements were run by this review.

Reviewed C3 working-source SHA-256 bindings, relative to `prototype/`:

| File | SHA-256 |
|---|---|
| `src/joint_cell.rs` | `2737ec3b2eef37860c39d0f7b61b4c587ccf646d6be146f5fdb039f19c38ea29` |
| `src/map.rs` | `025d48dca1e7b1b7019b2d73c3f39a8d14c15a56b06b256447470230a377fdec` |
| `src/store.rs` | `cbf807055f3b7af4a9c6da8f3e135cd3138412b31413fa0e2e75908d2e21e8e7` |
| `src/durable.rs` | `f7442d16b14a8e860cfe578d232f799dde148ef97258068a03fc66b412e2263c` |
| `tests/semantic_audit.rs` | `40982e1a96a259fb1a11e51b2dc7f86327d972a472292cc1f9994be71b2400b6` |

## 1. Single-minimum closure

For every nonempty cell, slot 0 contains a minimum-deadline owner. At occupancy
at least three, slots 1 and 2 encode continuation by strict identity order.
At occupancy zero, one, or two, the first inactive word stores the bit.
The inactive-word rule is important: a low-occupancy certificate never
overwrites a live fingerprint.

The actual C3 branches preserve this invariant:

* Insertion into occupancy two consumes the inactive certificate word only
  after reading its bit. If the new owner is the minimum, the old two owners
  form the routing pair in the required order; otherwise, the new owner and
  old slot 1 form that pair. At most two old owners change positions.
* Removal from occupancy three first leaves the minimum in slot 0 and a
  contiguous two-owner prefix, then writes the bit into now-inactive word 2.
  Removal of slot 0 at occupancy four chooses a true surviving minimum. A
  minimum chosen from the old pair leaves a pair vacancy that the tail fills
  with one or two transfers; the complete bound is three survivors.
* A renewal of a nonminimum owner requires only the old slot-0 deadline. An
  earlier new deadline promotes that owner. Extending the selected minimum
  requires a search, but the previous minimum is a lower bound on every
  unchanged resident. Finding that old value permits a sound early stop.
* Promotion from slot 1 or 2 uses either a direct swap or a three-owner cycle.
  The cycle reverses precisely the order that made the direct swap unsuitable.
  It leaves the newly selected minimum in slot 0 and preserves the routing bit.

Ties and `None` (infinity) require no unique-minimum assumption. A retained
equal minimum remains a valid witness. An infinite selected minimum cannot
be extended, so the extension-only early-stop branch never uses infinity as
an unjustified finite lower bound.

## 2. Packed metadata closure and exact identity

The packed control uses four 61-bit inline fingerprints. The high three bits
of word 0 encode a two-bit argmin position and the continuation bit. It is a
strong explicit-metadata control, not a new publication protocol or an
information-free minimum.

`matches` masks the inline fingerprint, then checks the full 64-bit hash in
the native Record and the complete key. Thus collapsing three inline hash
bits changes filtering cost, not the accepted key identity. An occupied
candidate can require a pointee read even when the full hash later differs.
The measured comparison must include that cost.

Insertion and removal save the old bit/argmin before overwriting descriptor
words and restore metadata afterwards. In particular, a tail moved to slot 0
temporarily supplies an ordinary fingerprint word, after which the metadata
is rebuilt. Removing the chosen winner searches after compaction. If an
unremoved winner was the moved tail, its argmin is remapped to the hole.
Other removals preserve the old argmin. Empty cells use canonical argmin zero
and do not dereference an owner; all-infinite nonempty cells still choose an
occupied index.

No insertion moves a survivor. Removal performs at most one tail transfer.
Renewal performs no owner movement and searches only when the selected
minimum is extended. Its early stop has the same old-lower-bound proof as
the single-witness controller.

## 3. Composition with the actual Store

Both representations retain a complete native Record in a unique Box. The
controller moves only descriptor words and Box owners. Record addresses and
the addresses of nested native allocations stay unchanged through these
movements and region-map growth.

That address stability is not permission to trust a cached position. A
transaction records positions before its FnOnce callback, then may reserve,
renew, remove, or replace earlier keys. Each later change calls `resolve`
under the held region guard, rechecking occupancy, full hash, and complete
key. The same rule protects prepared positive hints. A removed and reinserted
key is observed as the current incarnation; the hint never claims historical
incarnation identity.

The region guard continues to supply native lifetime and publication. New
cell metadata does not remove that synchronization. In particular, an active
read callback prevents unrestricted owned removal until its borrow ends.
Callback panic occurs before mutation; changing the controller does not
permit partial application of staged transaction changes.

### Eq+Hash compatibility through ephemeral address order

The final C3 controller replaces key ordering with `(full hash, Record address)`
ordering. Every Record is nonzero-sized because it contains a full u64 hash;
distinct simultaneously live Box allocations therefore supply distinct native
addresses. The owners' addresses remain fixed while descriptors move. This is
a strict stable order for the currently live identity set, including full hash
collisions, and needs no Ord implementation on K.

The implementation compares addresses obtained from live references. It does
not construct a dereferenceable pointer from an integer, publish an address
as a lifetime certificate, or serialize that address. Incoming records remain
boxed before comparison and insertion. Region-map rebuilding transfers those
same Boxes, so the comparison order of surviving owners remains valid.

Address reuse after removal is not a stale-hint authority: the guard excludes
concurrent owner mutation during resolution, and every hint checks current
hash plus exact key. Historical incarnation identity is not promised. Recovery
creates fresh allocations and reconstructs the physical certificate through
normal insertion; it must not restore an old permutation while assuming its
previous address order still holds.

## 4. Independent integrated tests

The expanded `prototype/tests/semantic_audit.rs` currently has ten tests and
passes with Rust 1.100.0 / Edition 2024 and `--all-features`. Added C3 coverage:

* 10,000 mixed steps for each SINGLE/PACKED and cached/uncached combination,
  compared with a separate BTreeMap of resident value/deadline pairs. Together
  with the three preexisting combinations, this is 70,000 complete-store
  steps. The model covers replacement, removal, renewal, sweep, and three-key
  transactions under complete hash collisions.
* A deliberately hostile hasher supplies eight different full hashes with
  identical low 61 bits. Different exact keys also repeat each full hash.
  Both new controllers execute one-cell transaction moves, overflow,
  replacement, expiration, growth, stale positive hints, and formerly negative
  prepared reads against those identities.
* Non-Clone values retain their native Record and nested-buffer addresses
  through survivor movements and growth. An owned removal returns the exact
  nested buffer. A scripted lifetime records exactly 66 constructed and 66
  destroyed values, including replaced, expired, and removed objects.
* The paused-borrow/owned-extraction test and the callback-panic/duplicate-key
  test now independently run through both new controllers and the original
  pair controller. These are actual API executions, not a Local Seal inference.
* A key type deliberately implements Eq and Hash but neither Ord nor Clone.
  Under complete hash collisions it executes all three representation families
  through transactions, replacement, expiry, renewal, growth, prepared lookup,
  and owned value removal. This separately checks the relaxed public bound;
  the controller author's abstract owner labels are not substituted for it.

Executed command:

```sh
/home/agent/.cargo/bin/cargo +1.100.0 test \
  --manifest-path research/round5-integrated/prototype/Cargo.toml \
  --all-features --test semantic_audit
/home/agent/.cargo/bin/cargo +1.100.0 clippy \
  --manifest-path research/round5-integrated/prototype/Cargo.toml \
  --all-features --test semantic_audit -- -D warnings
```

All ten tests and focused strict Clippy passed. The first Clippy pass identified
two needless range-loop warnings in the new renewal searches; the controller
author changed them to enumerated owner iterators without changing the repair
logic. This is finite functional and ownership evidence,
not a proof of arbitrary scheduling, a new weak-memory protocol, or a
hardware performance result. The tests do not count allocator bytes, PMU
events, or time per operation.

## 5. Review outcome and scope corrections

No semantic blocker was found in the reviewed SINGLE/PACKED branches or their
current guarded Store composition. The module-level description and the
insertion movement comment originally described only the pair family; the
controller author was notified to scope them to the selected representation.
SINGLE may move two old owners on insertion, and PACKED explicitly stores a
continuation bit and argmin.

The whole-store reference checks are independent evidence. The controller
author's exhaustive transition counts must remain attributed to that author;
they are not recounted as independently generated checks here. The pointer-order
certificate and Eq+Hash bound received the follow-up review and independent
test above. Further durability integration or an unlocked reader path needs
its own bounded follow-up audit.
