# U9 persistence inheritance and completion scope

Read-only source audit, 2026-11-30 (Asia/Shanghai). This note records inherited
evidence and an execution plan; it is not a new performance or recovery receipt.

## Fixed inheritance

| Track | Fixed source / evidence | Decision |
|---|---|---|
| U8 / #51 | measured `224a684d4eb7e19c7e1a13038c6eb4f74d943d16`; evidence `d97179f6e91dece403cab8a4dd0498abdec0f0fb` | Keep baseline; checkpoint upgradable-read candidate did not pass CPU/throughput/tail gates. |
| S / #49 | measured `64edb1cb2b4b1203873b284272819c745368bd77`; evidence `fea801e0e62a8936300f9520768d37836c7986ab` | Keep baseline; narrow candidate has workload-dependent benefits and repeatable adverse cases. |
| F8 | current inherited head `cb6b816923bd6f074599e7eda7afed3dea2df7d5` | U9 must record its own built input and ELF identities. |

S's two-file candidate changes `journal.rs` and `durable.rs` (71 additions,
22 deletions): at most four ready transaction frames use eight stack iovecs;
non-TTL durable changes avoid the wall/monotonic clock mapping. Short writes,
EINTR, zero progress and fail-stop handling remain. WAL format, CRC, atomic frame
boundaries, group commit, sync-before-publication and checkpoint namespace sync
ordering remain. Apply hunks only; do not replace F's entire `durable.rs`.

S completed 75 main runs, eight lifecycle runs, 22 syscall-fault cases and 7,558
independent source/arithmetic/oracle checks. CPU paired medians improved
0.60%-5.33%, but 64-byte single-worker write P95/P99/P99.9 regressed in all three
repeats and 4-KiB concurrent-write throughput regressed in all three (paired
median -2.33%). Only mixed50 improved throughput, CPU and all three tails in
every repeat. These results do not establish an unconditional optimization.

Sources: [S final handoff](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7259876219),
[two-file integration scope](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/F_HANDOFF.zh_CN.md),
[complete comparison contract](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/COMPARABILITY.md).

## Important causal exclusion

The U8 three-row 0.372-44.204 ms mixed20 P99 range is from `mem-mixed20-nazo-*`:
in-memory `Store`, no checkpoint, no maintenance and no transaction call.
`Engine::apply` invokes one-key `read` or `insert`. The measured path does not
execute all-shard checkpoint locks, durable sync or transactions. Those cannot
be direct causes of these three specific observations. Separate checkpoint and
transaction intervention cohorts can measure their additional blocking effects.
The old records cannot distinguish scheduler delay from lock wait after the fact.

Source: [fixed U8 harness](https://github.com/nazozero/nazo-state/blob/d97179f6e91dece403cab8a4dd0498abdec0f0fb/research/tail-stability/bench/src/main.rs).

## Missing persistence measurements

The old 12-row plan saved five complete receipts: Nazo/Kevy/Redis/Valkey r0,
plus Kevy r1. The remaining seven are missing receipts, not observed failures:

- `sync-redis-r1`, `sync-valkey-r1`, `sync-nazo-durable-r1`
- `sync-redis-r2`, `sync-valkey-r2`, `sync-nazo-durable-r2`, `sync-kevy-durable-r2`

All rows use mixed20, 6,000 scheduled requests/s, 20 seconds of measurement,
one second of continuous-schedule warmup, 1,024 keys, 64-byte values,
256 embedded shards, four workers and no spin pacing. Each row has 120,000
measurement requests: 840,000 across the seven missing rows, 1,440,000 across
the complete 12-row matrix. The RESP default is four I/O threads, AOF always,
no automatic rewrite and all lazyfree settings disabled.

`results/durability-plan.json` repeats the complete original plan under distinct
`u9-sync-*` IDs. Each `source_identity` maps the old ID, its historical status,
the original fixed plan commit and a new-cohort label. Full new repeats are
necessary because this execution environment and newly built ELF are distinct;
do not append them to the old JSONL or erase the seven historical missing rows.

Source: [original plan](https://github.com/nazozero/nazo-state/blob/d97179f6e91dece403cab8a4dd0498abdec0f0fb/research/tail-stability/results/durability-plan.json),
[original completeness manifest](https://github.com/nazozero/nazo-state/blob/d97179f6e91dece403cab8a4dd0498abdec0f0fb/research/tail-stability/results/artifact-manifest.json).

## Correctness and comparison boundaries

Old U8 timing checks full final payloads but does not reopen storage, and each
write preserves the key's previous fixed payload. It is not a per-write version
oracle or a crash/recovery test. New versioned-oracle or reopen checks must be
identified as new harness behavior; inherited S faults are separate evidence.

Four-engine timing is limited to successful single-key synchronous acknowledgment
on established files. Kevy 7.0.0 can expose its changed value after sync returns
an error. Its multi-shard `atomic_all_shards` is not crash-atomic across logs:
S's interruption after the first shard sync recovered 59 new/69 old keys. The
single-shard atomic control recovered all 128 new keys. These failures exclude
claims of complete failed-I/O or cross-shard transaction equivalence.

Redis/Valkey AOF always synchronizes before sending write **and read** replies
on the audited successful path. Their ordinary incremental RESP AOF integrity,
Kevy's repair policy and directory lifecycle differ from Nazo's CRC and strict
recovery. Keep no-rewrite timing labelled as a bounded append phase, and charge
full lifecycle separately. Process-kill evidence does not prove physical power
loss or device cache behavior.

## Profiling gap and ownership

The U8 two fixed-ELF checkpoint profiles were not executed. Its executor has
old absolute paths; a U9 invocation must record new ELF and perf identities.
Software on-CPU samples locate running work but cannot measure off-CPU sync
waits or prove cache-coherence causes. Separate worker/checkpoint TIDs from
main-thread preload and final verification. Full thread lifetimes also include
warmup and setup; they are not exact measurement-window CPU attribution.

S's later 181/202/88 user-mode samples are a separate small diagnostic and do
not fill U8's two missing profiles. U owns open-loop attribution and checkpoint
read admission. P owns transaction retirement/locking/lifecycle implementation;
S owns WAL/serialization/group-commit/sync/recovery implementation; F owns final
integration. No changes to their branches are required for this audit.

## Reference build recovery

S's fixed CI recipe clones Redis tag `8.12.0`, verifies commit
`215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2`, then runs `make -j2` with the default
allocator. Valkey tag `9.2.1` is
`d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef`, built the same way. The live GitHub
tag API was independently read and confirms Redis's exact commit.

The old F/U Redis ELF SHA-256 is
`cbe53b6da9309e370f02eb197193bf0590b9840d2222561c22b934df4e8d2164`;
the distinct S CI Redis ELF is
`4001b2124c0fd911348e9d282cda23b9d98bd8522389cfea8f54382e9b79b811`.
Both report Redis 8.12.0 and jemalloc 5.3.0. A rebuilt executable needs its own
receipt and must not be called either historical ELF.

Sources: [fixed S CI recipe](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/.github/workflows/durable-performance.yml),
[Redis tag API](https://api.github.com/repos/redis/redis/git/ref/tags/8.12.0),
[F exact-binary archive script](../42-complete-engine-round8/audit/archive_fixed_binaries.py).
