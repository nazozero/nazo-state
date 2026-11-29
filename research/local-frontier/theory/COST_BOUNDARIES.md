# Necessary obligations versus representation costs

The governing objective is minimum necessary work and actual performance.
Originality is not an acceptance requirement. This note is a cost/contract map,
not a universal instruction-count or cell-probe lower-bound proof.

The source of the ordinary contract is the fixed Baseline
`306d40af3cbf2fa591ddc7735064078ce2000903`, `docs/semantics.md` and `src/store.rs`.
Memory mode, synchronous durability and historical snapshots are separate APIs.

| Operation | Necessary obligation under this API | Costs not implied by that obligation |
|---|---|---|
| Borrowed point read | Exact key/absence decision; no mutable-directory race; native value alive throughout callback; protected-time expiry | Whole-store snapshot, historical Root, per-object Arc, copying the payload |
| Non-expiring read | Same safe lookup and borrow | Reading a clock |
| `update(FnOnce)` | Protect all dependencies before executing the one-shot callback; stage before publication; no duplicate invocation | Speculatively invoke then retry the callback, a global Root CAS, whole-directory copying |
| Synchronous owned remove/replace | Unique old V only after its usable borrows end | Waiting for every unrelated reader, global epochs, retaining all versions of unrelated keys |
| Declared-key transaction | Isolate the complete declared read/write footprint and publish all changes atomically | A shared helpable descriptor when blocking local exclusion suffices, a global snapshot of undeclared keys |
| Reclamation | Close both present and future valid access to the removed identity, transfer destruction once | A separate retirement queue or Owner index if the operation already owns the exact death |
| Dynamic insertion | Preserve exact key identity and usable routing as capacity changes | Rebuilding all metadata on every replacement; hash-table growth is an occasional separate cost |

There are genuine tradeoffs. A non-Clone V still borrowed by a paused callback
cannot be handed to a caller with unrestricted destruction/mutation rights.
The associated owning return must wait unless the API or representation changes.
That says nothing about unrelated keys or about a global epoch. A callback with
side effects cannot safely be replayed to hide optimistic conflicts. Conversely,
ordinary reads have no right to revisit an old directory after returning, so
there is no requirement to retain old directory versions for them.

## Costs actually introduced by this prototype

For P registered participants and S fixed shards, announced modes allocate
64-byte slots per participant/shard, plus participant claims. A point writer
scans P slots in its own shard; a projected retirement may need another P-slot
pass. A proved all-empty first pass can eliminate the latter. A transaction pays
the scans and gates for its distinct footprint shards. Disjoint shards share no
protocol CAS or permission line, but the allocator and operating system still
have their own sharing. Keys in the same shard retain a common writer gate.

The immutable native-node layout adds one allocation and one indirection for
each replacement. This lets a reader outlive directory mutation safely. It is
not necessary for Baseline's simpler callback-under-lock implementation, which
stores the native V directly in its mutable record. Same-layout Locked and Scoped
controls isolate the publication mechanism; the actual inline Baseline is the
stronger end-to-end control and must govern general replacement decisions.

The projected path narrows LOOKUP to an exact Node using an extra Release store.
Scoped readers need no such narrowing. Locked readers need no participant scan
or per-shard matrix. The reader side's reduced central RMW work is traded for
writer scans, native allocation, protocol branches, and potential spin/yield
tail costs. Counting only successful CAS instructions would conceal that trade.

There is no learned or uncharged global index, helper registry, historical
membership search, numeric-generation wrap, or O(N) copy per ordinary mutation.
There is still hashing/equality, ordinary collision behavior, local table growth,
participant work and user callback cost. No global complexity or hardware-optimal
claim follows from removing a research-only O(N) path.

## Selection rule

Use the actual Baseline when its complete path is better. Keep a more complex
mechanism only for a measured workload where its benefit pays for its costs.
For example, a read-heavy hotspot may justify distributed reader indicators;
a pause-sensitive workload may justify exact projection. Neither feature is
required to replace the default just because it can be proved correct.

The descriptor expected-identity closure note preserves a useful failure rule,
but its abort-time O(k) neutral publications have no measured justification in
this ordinary API. It remains outside the implementation. F/Q constructions are
also not combined without a distinct complete-path advantage.
