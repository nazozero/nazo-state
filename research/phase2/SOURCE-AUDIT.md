# Source path audit

Kevy is the official 7.0.0 source with `default-features=false, features=[core,persist]`, not the full default feature build. Config::default only restores runtime defaults within that build.

All Nazo paths below are relative to the frozen production `1be418ac`; checked crate files and versions are in identity JSON. Numbers are properties of these implementations, not a hypothetical optimal algorithm.

| Mechanism | Exact source | Evidence boundary |
|---|---|---|
| Ordinary native read | `src/store.rs:266` → `prepare_read:378` → `PreparedRead::read:184`; hash once, select shard from separate hash bits, shared guard, HashTable lookup, lazy TTL, borrowed callback | No per-read allocation in software counts. RandomState is retained. Separate hashing, guard and bucket CPU contributions are not measured |
| Ownership return | `src/store.rs:487` remove, write guard dropped before returned native value destruction | Actual trace resolves BTreeMap/Record Drop under glibc free; no inference from a compiled but unexecuted Sync branch |
| Sparse expiry | `src/store.rs:712` scalar expiry gate, then due-shard lock and extraction; `note_expiry:149` conservative minimum | Already adopted architecture; no repeated old full-matrix TTL study |
| WAL frame writes | `src/journal.rs:192` header `write_all`, payload `write_all`; `append_batch_with_sync:113` optional compile-time sync | Two write calls per transaction plus setup. Safe short-write completion/error poisoning must survive any gather-write candidate |
| Prefix barrier | `src/durable.rs:130`, `src/commit.rs` (current completed tickets and journal ownership) | Inherited #92 contract. No new error or failure guarantee asserted by this performance run |
| Official Kevy hashing | registry `kevy-hash-7.0.0/src/lib.rs:1-21`; embedded `src/shard.rs:39`; store map uses KevyHash | Official no-seed/no-DoS-resistance declaration; not equal to Nazo default security |
| Kevy borrowed read | `kevy-embedded/src/ops.rs:105`, `kevy-store/src/string.rs:173` | Routing hash plus map lookup, shared/writer selection and value representation dispatch |
| Kevy GETDEL | embedded `src/ops_p2.rs:249`, store `src/string_rmw.rs:94` | Live-entry validation, remove, representation to owned Vec. No extra allocation observed for the tested 64B representation |
| Kevy atomic set | `src/ops_atomic_all.rs` guard vector, per-key undo, touched HashSet, queued command data; public cross-shard atomic entry | Memory atomicity compared, not cross-file recovery equivalence |
| Kevy normal MSET/MGET | `src/ops_p3.rs:25/78` | MSET is per-shard groups; MGET locks one key at a time. No substitution for a whole-snapshot transaction |
| Kevy persistence | `kevy-persist/src/aof.rs:333-381`, `aof_sync.rs:95-130` | Always flushes/syncs outside defer windows. No/EverySec can retain user-space buffered data until tick. Not identical to WriteStore successful-OS-write contract |
| Redis write-before-reply | pinned `src/server.c` beforeSleep (flush at 2100 before pending writes at 2148); `src/aof.c` flushAppendOnlyFile | Multiple command buffers can share physical flush; Always syncs. Engine mutates before AOF flush; failure/publication contract differs from Nazo |
| Valkey write-before-reply | pinned `src/server.c` beforeSleep, `src/aof.c` | Same comparison category; actual traced fdatasync counts retained, no assumption based only on mode name |
| Service bound/execution | `crates/nazo-state-server/src/` reactor/command/read/write modules | Original fixed limits and backpressure retained. TCP measurement contains kernel/network/scheduling; no fabricated direct engine-time metric |

The retained interface ELF has a 546-byte Nazo read instantiation (`0x14c8d0`, 0x222 bytes), a 534-byte Kevy get_with instantiation (`0x149a10`, 0x216) calling a 1,148-byte get_shared_with (`0x14ad60`, 0x47c). These are one monomorphization each, not the entire hot path or a causal instruction-cost total. Larger/smaller static code is not itself evidence of slower/faster execution. Hardware cycle access was rejected with EPERM.
