# Kevy 7.0.0 durability boundary probes

These are correctness probes, not performance benchmarks. The dependency is
`kevy-embedded = 7.0.0`, with only `core,persist` features. Its published
`.cargo_vcs_info.json` identifies commit
[`e756b61f68c90f889757914eed4ebe608e1ea0dd`](https://github.com/goliajp/kevy/commit/e756b61f68c90f889757914eed4ebe608e1ea0dd).
Do not substitute the other cached Kevy checkout at `c9ab549...`.

The unmodified library uses `AppendFsync::Always`, manual maintenance and no
eviction. `fault.c` interposes Linux `fdatasync` only for an AOF descriptor,
only after the Rust probe creates its arm file. Dataset creation and its syncs
complete before arming. No production source or dependency was patched.

## Reproduce

Requires Linux, a C compiler, Python 3 and Rust 1.100.0. From this directory:

```sh
cargo +1.100.0 build --release
python3 run.py
```

If dependencies are already cached, the Cargo build also works with `--offline`.
`run.py` builds `fault.so`, creates a fresh directory for each scenario, checks
the child exit status and removes that scenario's data after recording the
result. The retained evidence is `results.json`; no database images or binaries
need to be committed.

## Results

| Scenario | Injected boundary | Observation |
|---|---|---|
| `error` | Replace the armed AOF `fdatasync` with `EIO`; the real sync is **not** called | `set(k,new)` returns an I/O error, then `get(k)` succeeds and returns `new` |
| `crosscrash` | Two shards; call the real AOF `fdatasync`, then `_exit(86)` immediately after its first armed successful return | A 128-key `atomic_all_shards` transaction recovers as **59 new + 69 old**; both shard logs report clean replay |
| `crash_single` | One shard; same real-sync-then-exit hook, using `atomic` | The 128-key transaction recovers as **128 new + 0 old** |

The cross-shard transaction had not returned an acknowledgement. This does not
make a partial transaction valid: acknowledgement survival and transaction
all-or-nothing recovery are distinct requirements. The single-shard control
shows the difference is the cross-log commit boundary, not a missing actual sync
in the hook. Its one successful crash point is not an exhaustive proof of the
single-shard implementation.

The error probe establishes successful **read visibility after a failed sync**;
it does not assert that the bytes were physically lost. They may remain in the
operating system's cache or reach storage independently. The stronger contract
under study requires a successful persistence barrier before such visibility.

`_exit` terminates the process without running Rust destructors or flushing
the other shard's userspace buffer. It is a deterministic process crash, not a
power cut, VM reset or kernel crash. These probes do not validate new directory
entry persistence, storage-controller honesty, snapshot rename durability,
arbitrary I/O failures, or all torn-tail positions.

## Source explanation

* [`ops.rs::Store::set`](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs)
  modifies the in-memory shard, then calls `commit_write`; on error the write
  guard is released without restoring the previous value or disabling reads.
* [`store_glue.rs::commit_write`](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store_glue.rs)
  forwards to AOF append.
* [`aof.rs::Aof::append`](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/aof.rs)
  flushes the buffer and calls `sync_data` for a non-deferred `Always` append.
* [`ops_atomic_all.rs::commit_group_all`](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops_atomic_all.rs)
  brackets each shard log independently and ends/syncs those groups in sequence.
  There is no cross-shard durable decision in this path.
* [`aof_txn.rs::Aof::end_group`](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/aof_txn.rs)
  writes that log's commit marker before its sync; a later shard has not reached
  this stage when the first shard's hook exits the process.

Consequently, the fair successful-transaction control is `shards=1` with
`Store::atomic`, not `atomic_all_shards` over multiple persistent shards. The
remaining failed-I/O and namespace durability differences must still be stated.
