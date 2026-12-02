# Independent Store / native lifecycle / transaction / TTL review

Reviewed 2026-11-30, against the final candidate working tree at
`/workspace/scratch/1073b4257a09/nazo-state` and F9
`0315067ab2db031e88f5e73a81ff8d7a663ae543`. The candidate was initialized from
F9's eight production/build inputs. The final differences are the separately
reviewed journal directory-sync retry correction and removal of postcard's
unused default dependency feature (Cargo manifest/lock changes). `src/store.rs`,
`src/durable.rs`, `src/commit.rs`, `src/lib.rs` and the toolchain input remain
exactly F9. `production-inputs.json` records all eight final hashes and their
F9 comparisons; the final source manifest covers the complete delivery. The
F9 source used by CNB #62 was independently identified by prior F as the same
eight inputs. F11 source and #62 reassessment were recovered from the existing
local repository, HEAD `219d81f`.

## Conclusion

No reproducible correctness or memory-safety defect was found in `src/store.rs`
under the documented public contract. Recommend **zero core changes** from this
review. This is a source and existing-test review, not a formal proof, performance
result, or a claim that arbitrary callbacks/destructors can violate their stated
requirements safely. No new performance process or redundant test was run.

## Reviewed invariants and evidence

| Area | Source / invariant | Existing meaningful coverage |
| --- | --- | --- |
| Borrowed native values | `store.rs:151-158, 164-169, 233-255`: the read guard lives through the callback; PreparedRead holds a store/shard reference and a borrowed query, not an unguarded value address. `lib.rs:17` forbids unsafe code in this crate. Rust type bounds retain native non-Clone and non-Serde memory types. | Compile-fail borrowed-reference escape doc test; `tests/state.rs:13,545,570`; native high-alignment 4 KiB values in `store.rs:815-890`. |
| Safe default hashing and collision identity | `store.rs:171-184,193-214,217-221,250`: constructors keep RandomState; ordinary read hashes once; shard selection reuses that hash. Every lookup checks full key equality. Resident hash is reused only for storage relocation; there is no replacement with deterministic trusted-key hashing. | `tests/state.rs:317,570`; `store.rs:839` verifies collision identity and forbids user Hash/Eq during explicit shrink. |
| Single-key publication | `store.rs:375-388`: lookup/liveness/callback all occur while one shard is write-protected; before_publish precedes state/TTL-summary changes. Keep is a no-op. The callback runs exactly once. | `tests/state.rs:156,196,217,334`; internal `failed_before_publish` / expiry-gate tests at `store.rs:649,684,707`. |
| Declared-key atomic transaction | `store.rs:452-492`: duplicate logical keys rejected before callback; sorted deduplicated complete lock set; one post-admission TTL timestamp; complete commit hook before writes. All successful writes remain protected until `drop(locked)` at line 554. | `tests/state.rs:183,249,372`; independent history search at `tests/linearizability.rs:105-225` plus stale/fractured-history negative controls at line 230. |
| Cached first transaction lookup | `store.rs:472-549`: replacement/deadline-only changes preserve saved bucket indices. Actual insertion/removal invalidates only the corresponding locked shard; later accesses re-find the full key. | Model across growth/deletion/expiry in `tests/state.rs:372`; colliding mixed non-Clone owners with growth/removal in `tests/transaction_retirement.rs:175`. |
| Ownership transfer and reclamation | `store.rs:337-348,351-365,419-425,554-557,603-606`: removal transfers one owner; successful retirement and occupied conditional-insert rejection release guards before synchronous Drop. No background reclamation or Arc clone is added to borrowed reads. | `tests/native_lifecycle.rs:123,185,224`; `tests/transaction_retirement.rs:107,175`; `tests/state.rs:440,505`; key/value Drop order and sweep progress in `tests/storage_reclaim.rs:75,159,232`. |
| Exact logical TTL | `store.rs:77-89,296-318,471-485`: liveness is sampled after admission, a deadline is exclusive, and transactions use one snapshot time. Setter refuses expired entries, preserving native value without resurrection. | `tests/state.rs:36,65,111,289`; `tests/ttl.rs:46,73,93,124,172`. |
| Conservative sweep summary | `store.rs:97-123,566-606`: atomic scalar only skips work; exact per-record deadline under write lock decides deletion. Mutation lowers bound after commit success; sweep recomputes bound while holding same write lock. Saturation rounds toward early work, never late visibility. | `store.rs:649,666,684`; `tests/state.rs:80,111`; renewal/cancellation/sweep concurrency in `tests/ttl.rs:124`. |
| Explicit capacity maintenance | `store.rs:610-623`: one shard at a time; cached hash for relocation; no change to deadlines or logical contents; no automatic shrink ordinary-path tax. | `store.rs:755,839,894`; durable WAL-preservation/reopen test `tests/storage_capacity.rs:38`. |

## Contract boundaries to retain in the final audit

1. Callback panic rollback covers staged store changes. It does not undo external
   side effects or mutation through shared interior-mutability aliases.
2. Hash/Eq/key identity must obey ordinary Rust collection contracts. Hash, Eq
   and Drop must not panic or re-enter this store; callbacks must not re-enter.
3. Successful retired/rejected owners are synchronously destroyed after unlock.
   Error/unwind cleanup is a different path: `before_publish?` at store.rs:388
   and the commit-error exit at store.rs:492 can drop staged values while guards
   still live. The prior F9/F10 reviews already disclose this. It is not a new
   regression or authority to revive the rejected P8 cleanup candidate. Do not
   advertise all arbitrary destructor execution as lock-free.
4. A `PreparedRead` is valid only for a stable query identity. It still validates
   the current record and TTL; it does not retain an old incarnation or promise
   a stable native address across growth/shrink.
5. `resident_len` and `shrink_to_fit` are non-atomic observations/maintenance across
   shards. Sweep is bounded by visited shards, not by time or number of entries.
   Cleanup may lag; ordinary APIs still hide logically expired records exactly.
6. Bounded concurrent-history tests establish the tested histories; they are not
   an exhaustive model of every scheduling or weak-memory execution. No wait-free
   or fairness guarantee is added during convergence.

## Verification handoff

The inherited tests already target the concrete risks above. Run the normal final
candidate debug/release, doctest, fmt and strict Clippy gates once after all final
tree edits, recording the candidate identity and actual result. No new mirror
tests are justified merely by this no-change review. Persistence internals,
filesystem assumptions and crash recovery are reviewed by the separate durable
reviewer.
