# Necessary semantics and the shortest correct data path

## Governing decision

The user clarified the objective during the sixth round: minimize necessary
computation and obtain the strongest real performance. Originality is optional;
theory, representation unification and extra capabilities are not reasons to
retain slower or more complicated machinery. This audit supersedes any reading
of the earlier notes that treats a new structure as the intended outcome.

The first question is what the public API actually promises. A shorter correct
contract can make a large part of a candidate's work unnecessary.

## 1. Native non-Clone values do not require stable addresses

Consider the ordinary sequential interface:

```rust
fn get(&self, key: &K) -> Option<&V>;
fn insert(&mut self, key: K, value: V) -> Option<V>;
fn remove(&mut self, key: &K) -> Option<V>;
```

`V` can own a `String`, a `Vec`, a file handle, or a custom `Drop` implementation
without implementing `Clone`. Ownership may be moved into a table, between its
slots, and out on removal. A move does not run the destructor and does not
require cloning the contents. The `&V` returned by `get` is tied to the shared
borrow of the table; safe Rust cannot perform an overlapping exclusive update
through the same table while that borrow remains in use.

Therefore an inline `hashbrown::HashMap<K,V>` can satisfy this contract. A
growth operation may change the address of its inline `V` without breaking any
promise above. The backing allocation of a moved `String`/`Vec` is also not
automatically copied merely because its owning handle moves. Exact details
depend on `V`; no universal zero-byte or zero-cost move is claimed.

The official Rust [`Pin` documentation](https://doc.rust-lang.org/std/pin/)
distinguishes address-sensitive invariants from ordinary movable values. The
[`HashMap` API](https://doc.rust-lang.org/std/collections/struct.HashMap.html)
does not require `V: Clone` for ordinary insertion, lookup or removal. These are
language/API facts; the local Rust 1.100.0/Edition 2024 tests should exercise the
same contract with a non-Clone drop-counted payload.

`Drop` is not `Pin`. Arbitrary unsafe self-references are not automatically
protected by putting an object in a map. If callers need a genuinely pinned
object, they can store a suitable owning pinned value as `V`; imposing an
allocation and stable-address guarantee on every value is a separate API choice.

## 2. What each additional promise actually buys

| Contract | Necessary work it can justify | Work it does not justify by itself |
|---|---|---|
| Arbitrary `Hash + Eq` keys, exact collisions | A sound candidate path and exact equality for remaining ambiguous keys | Pointer ranking, a fixed address, an arena, cached hash for every possible key type |
| Native non-Clone `V` and borrowed `get` | Ownership transfer and exactly-once destruction; borrows remain valid for their Rust lifetime | Per-record Box/Arc, pinning, relocation prohibition |
| Stable native address across structural updates | A representation preserving the promised pointee's location | Any particular arena, color scheme, global registry or shared refcount |
| `Pin` or an explicit address-sensitive API | The relevant pinning invariant and safe projection/destruction | Automatically pinning unrelated table metadata or movable handles |
| Concurrent reads during update | A defined synchronization and lifetime protocol | Lock-free machinery, global linearization or read-side writes unless that API requires them |
| Exact lazy TTL on lookup | A deadline observation when a deadline exists, and a specified clock/visibility rule | A background expiration index when physical reclamation is not requested |
| Active expired-memory reclamation | A complete way to discover due entries and safely destroy them | A globally unified index if independent inexpensive summaries suffice |
| Multi-key atomic transaction | Atomic visibility of the declared scope and conflict rules | Applying transaction machinery to independent nontransactional operations |
| Synchronous durable commit | A recovery-valid record and the required persistence boundary | Claiming volatile structure benchmarks measure that cost |

Requirements in the last five rows belong to a whole state engine. A sequential
dictionary microbenchmark cannot prove them. Conversely, they must not be used
to burden a raw dictionary comparator when the measured candidate does not
implement them either.

## 3. Necessary ambiguity is not a universal CPU lower bound

For arbitrary keys exposed only through `Hash` and `Eq`, a fixed hash result can
be shared by any number of distinct keys. A finite fingerprint never proves full
identity. An exact candidate set must eventually use equality or another
semantically justified exact discriminator. This does not mean every successful
lookup must read every hash-colliding key: order, richer key interfaces, auxiliary
exact structures and an earlier hit can change the work.

Likewise, `ROBUST_OBSERVATIONS.md` proves impossibility only when its observable
state, allowed witnesses and capacities are fixed. Adding one inexpensive word,
changing the family, reading a native field already hot in cache, or abandoning
an unnecessary stable-address promise can invalidate the interface premise.
Those changes are allowed design choices. The theorem supplies no nanosecond,
instruction, cache-miss or complete-engine lower bound.

The address-color construction proves that a native hash read is unnecessary
for one bounded migration window *under its allocation invariant*. That is an
implementation access result. It does not prove a win over explicit bits in the
already-read header, a uniform allocator, inline storage, or a mature table.

## 4. Decisions for the current candidates

| Candidate/cost | Keep only if | Otherwise |
|---|---|---|
| Pointer-order route encoding | A complete-path win survives an optimized same-layout explicit control | Preserve the negative result; remove it from the implementation path |
| Colored native allocation | It wins after allocation, fragmentation, churn, misses and full resize are charged; any needed stable-address contract is explicit | Keep only as a bounded experiment; use the stronger simple control |
| Explicit four-bit route word | Saved complete-resize work exceeds its insertion/removal/space cost for the intended workload | Read the cached hash or use the table's ordinary resize |
| Cached full hash | Hash avoidance or relocation needs repay its node-size/traffic cost for the actual key mix | Recompute where cheaper, or retain only what the chosen table requires |
| Per-record Box/arena | The actual API needs its stable pointee or a measured locality/allocation advantage repays it | Store `K,V` inline when valid |
| A shared expiry/publication representation | It removes measured work while preserving both exact contracts | Keep independently simple mechanisms |
| More benchmark dimensions | They resolve a specific remaining decision or a required gate | Stop and use the already sufficient evidence |

No threshold here is an invented universal speed margin. Preserve uncertainty
and round ranges; choose from source-bound, equivalent-semantic comparisons.
An additional abstraction must earn its place through the actual workload.

## 5. Required comparator tiers

1. **Necessary-contract performance:** inline native Swiss and the simplest
   applicable Baseline. Both accept arbitrary keys/full collisions and native
   non-Clone values. No persistent native-address guarantee is added silently.
2. **Stable-address ablation:** candidate, explicit route bits, same-colored
   eager hash and uniform eager use equivalent owner/node layouts. This explains
   whether route extraction or allocator policy caused a difference.
3. **Whole-engine semantic evidence:** TTL, concurrent visibility, transactions,
   persistence and recovery are compared only when both sides actually execute
   the same contract. Missing capabilities remain explicit.

Do not turn tier 2 into the only performance verdict if tier 1 is the user-needed
contract. A candidate winning against equally boxed competitors can still be
unnecessary for a native sequential map that safely stores values inline.

## 6. What to preserve from the mathematics

Preserve exact counterexamples, valid scope conditions, the current-versus-peak
slab distinction, finite routing-window limits, and ownership invariants. They
prevent incorrect claims and unnecessary work. They do not require deployment
of the objects used to prove them. No further mathematical framework is needed
to adopt an existing simple structure that meets the actual requirements and
wins the controlled measurement.
