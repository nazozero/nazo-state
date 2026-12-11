# Ordinary KV control call-path audit

Read-only audit of the exact `harness/tools/redis_compat/pr158_session_g/driver.rs` stored in TWA artifact 16520313211 and capacity artifact 16520353985. Both bodies have SHA256 `1068c4c3392a9737c6031b34d447265da477571333227a1b0c9080e6bca0ca15`. No service, compiler or benchmark was run.

## Measured workload does not issue TS/TopK/HLL operations

| Archived driver lines | Actual control flow |
|---|---|
| 335–342 | `plan(kv-get/kv-set)` returns immediately. Setup only DEL `g:kv`, SET its 32-byte X value. Batch is GET X or SET Y followed by SET X. The returned plan has empty samples, `kv=true`, `topk=false`, `hll=None`. |
| 410–424 | `final_check` reaches the `plan.kv` early return at line 418 and only GETs X. It never reaches TopK count or TS range for either KV workload. |
| 529–542 | Only the exact workload names `durability-setup` and `durability-verify` enter the mixed TS/TopK/KV persistence fixture. Normal KV executes only its own setup, four KV warmup batches and KV final check. Reopen with a batch count also calls the same KV-only final check. |
| 193–204 | Native KV ops are `db.set(KEY_KV,value)` and `db.get(KEY_KV)`; only selected Op arms execute. |
| 599–611 | EmbeddedCommands forwards only the selected plan's argument vectors to the RESP2 EmbeddedConnection. `Step::new` at 73–75 maps those ops to DEL/SET/GET. |
| 613–625 | Each ordinary Memory observation creates its own ByteStore; Write/Sync open the observation's private storage path. The Python launcher creates a new temporary directory and new driver process per observation (`run.py`99–115). Earlier mixed durability controls do not populate the KV observation's store. |

Thus the driver does not accidentally exercise `weighted_average`, TimeSeries encoding or TopK/HLL operations during ordinary KV setup, warmup, initial verification, measurement or final verification. Merely importing the types or compiling all enum match arms is not a runtime call. The multi-workload driver still links module code, so its full-process memory includes possible code/data residency and harness layout effects.

## Runtime initialization qualification

The two surfaces differ in initialization:

- `Native::new`, frozen core `src/native/mod.rs`1223–1225, only wraps its backend. KV get/set at 1329–1333 use string/native byte operations; X/Y do not need string escaping and are not native TimeSeries values.
- `EmbeddedCommands::memory` calls `new` at frozen `crates/nazo-state-server/src/embedded.rs`29–49. This creates `Waiters::default`, a Session and connection state.
- Frozen `session.rs`42–51 derives Default with `timeseries: Arc<timeseries_cluster::Coordinator>` enabled by the full TimeSeries feature. Frozen `timeseries_cluster.rs`75–82 defaults an empty Coordinator containing `bytes: Arc<AtomicUsize>` in addition to its empty locks/OnceLocks. Thus a Commands KV observation **does initialize an empty TS coordination shell as part of the unchanged full runtime**. It does not create series data, run a TS query, call the changed TWA function, or call the changed TimeSeries/context encoding routines.
- These constructor source files are unchanged by both examined candidates. Their pre-existing allocation cannot itself establish the cause of the measured parent/candidate PSS difference.

Appropriate wording: **“The full-feature executable running only ordinary KV requests shows a memory difference; its cause remains unassigned.”** Do not describe it as proof of a new per-command TS allocation, proof of a new TS resource-initialization regression, or proof that no TS-associated runtime object was initialized. The Native/Commands harness is also not equivalent to a separately linked minimal KV-only application.
