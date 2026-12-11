# Session E: physical opaque ownership across a dynamic scope

Parent: `a98c02bc17a13e91c0667c4d1d1b6aa564b7cc6a` (raw catalog tracking and
staged byte admission plus the independently published compilation prerequisite).
Session A established the contract in PR158 comment7617739127: a physically
retained FT row continues to own its opaque catalog even when its deadline is
past. Real deletion/reclamation/replacement publication releases that ownership.

## Mechanism

Native whole-scope admission uses one `observed_entry(FT)` under the existing
guard. The service forwards that observation through a dynamic ScopeRows view,
respecting its current overlay: Delete wins over an expired predecessor;
Put/Representation remain physical even if already expired. Initial absence
cannot hide a new FT within the same scope.

Staged reuses its existing opaque state as `Option<bool>`: `Some(flag)` is the
fixed-key view's hint; `None` asks the dynamic view to inspect its current overlay.
The fixed-key false path does not acquire a RefCell borrow. The dynamic path
performs a point observation; it is not claimed to be cost-free. No public API,
new catalog flag or ordinary-path scan is added.

Search-off FLUSH selects reserved metadata from stored keys, including retained
expired FT/FD/FC. A private explicit metadata Delete can remove such a row from
the overlay even when lazy expiry is disabled. The generic AtomicRows and
ScopeRows::set paths are unchanged: ordinary DEL/UNLINK misses keep their original
return counts, physical retention, and WAL semantics. Full-Search service paths
do not compile the new private observation/deletion branches; full Search query
semantics are not changed by this opaque admission contract.

## Shared and private validation sources

The new public `tests/search_catalog_expiry.rs` has ten tests using APIs already
present before this fix. It covers direct/MULTI/EVAL/MULTI-EVAL, Native whole-scope
atomic rejection, callback failure, real source reclamation as an existing
lookup side effect, physical catalog reclamation, FLUSH within one scope,
ordinary expired DEL/UNLINK controls, and Write/Sync close-and-reopen after flush.
Its SHA256 is `15696854ce1ea53281832753427173c0221af0e6a966884744a2ac4e70dabb53`.

Five private overlay tests additionally cover initial absence, deadline-only
metadata edits, expired predecessor/delete/put/delete, flush/recreation, and
rollback without ownership/source/TTL/no-evict publication. The old three-test
public expired oracle is retained byte for byte with SHA256
`faf72c2bc14e162dc524cd7f1e12fb3fe6ef1843330464e85ffd2929fced9ec1`.

Physical test observations use empty-edit replay scopes, not a GET that would
reclaim the catalog being examined. Persistent raw Put with an already-past
deadline can recover as Delete under the existing WAL format; the tests first
prove in-process physical retention, then verify rejection, explicit flush and
the actual final reopen. They do not require an expired catalog to survive every
restart or claim new power-loss behavior.

The three-source shared handoff study will compile the same public oracles for
the original tracking parent with its common build prerequisite, the pre-scope
candidate, and this candidate, under core-off/service-off and core-on/service-off.
The original build failures remain retained. Runtime outcomes are pending; local
evidence is limited to formatting, source/whitespace checks and independent
static review. No new throughput, P99, CPU or memory result is claimed here.
