# External campaign admission and runner review

This is a static review of the campaign configuration and failure handling. It
does not add performance observations. The reviewed `run_external.py` snapshot
has SHA-256
`81a02181a68d2761f0a6a0df863bd971c0457a23ea593f33efe5c5df98eb5e31`.
Later runner revisions need their own identity in the campaign receipt.

## Final executable admission

The final harness passed strict Clippy, four negative or cumulative-state oracle
tests, an optimized build, and all **64 / 64** bounded qualification cases. These
short checks establish admission for the tested operations, not performance or
complete linearizability. The 64 cases comprise 48 memory API checks, eight Sync
write and changing-write clean-reopen checks, four server pipeline checks, and
four independent HDR quantile reconstruction checks.

| Artifact | SHA-256 |
| --- | --- |
| `/tmp/nazo42-r8-external-target/release/nazo-complete-r8-bench` | `eecf462bc55ace653be0c1639999e5ba80f1b20a8686bb4d5ca05bec9e1587b4` |
| `qualification-final.json` | `c657c5b7b55b836d8de87387c46aac536b224d988de0a1aeca89f5b371264a25` |
| `src/main.rs` | `b873fb7386a3b99b66017cecae877cf4506a7dbfe977ef4993f42287a18fef84` |
| `src/config.rs` | `1bb4b81db246aa6c90d61302bd962306a5ec026a2b08f0ff5237b50652bde5bf` |
| `src/engines.rs` | `e67b13a08a73b814f841757315681d04a6efcdf64f98ba80dba53546eb25bfb8` |
| `src/resp.rs` | `b2327535505a35f5969e6df00821b1d27d48f4543cb862042c6c1ede36732125` |

`build-final.json` records the complete source map before and after compilation,
the compiler, commands and qualification identity. `qualification-final.json`
records each command, configuration, exit status, terminal oracle, reopen oracle,
actual operation mix and HDR reconstruction outcome. The earlier Redis clean
reopen `LOADING` failure remains in `qualification-loading-failure.json.gz`; its
startup-only readiness fix is documented in `QUALIFICATION_FIX.md`. It was not
discarded or represented as a performance result.

The last admission revision disabled server automatic AOF rewriting and checked
that effective setting. Its complete 64-case qualification passed again. The
previous successful qualification, build receipt and source snapshot remain in
the `*-before-appendonly.*` artifacts. Its ELF remains at
`/tmp/nazo42-r8-qualified-pre-appendonly/nazo-complete-r8-bench`, SHA-256
`bb4f4403f8b7b268086ecbed848978c16389a387b3dcce10abb0a1e690488b66`.
The earlier success has not been rebound to the revised source.

## Admission and experiment controls that are present

- The runner requires the complete successful 64-case receipt and compares its
  source, benchmark ELF, Redis ELF and Valkey ELF identities against the actual
  campaign inputs. Every run checks the frozen source and benchmark identity;
  server runs also check the appropriate server identity.
- Three shuffled repetition blocks are declared before measurement. Seeds match
  across engines within each repetition. Duration is declared by scenario; there
  are no speed-selected retries or discarded slow observations.
- Primary scenarios compare Baseline, F7, the current candidate, Kevy, Redis and
  Valkey for read, changing-write, mixed50, churn and tx2 with one and four workers.
  Throughput and instrumented latency use separate fresh processes.
- A five-CPU affinity covers the full benchmark process and its inherited server
  process. CPU accounting includes both process roles. TCP deployment results
  remain distinct from the in-process algorithm comparison.
- The transaction tuning suite retains one- and sixteen-shard controls for all
  four embedded implementations. This makes Kevy's all-shard transaction locking
  policy visible without treating only its 256-shard setting as a strong limit.
- The read tuning suite retains a separately labelled 64-shard configuration.
  Results at different shard settings cannot be combined into an imaginary
  single configuration that has every scenario's best number.
- Server pipeline depth 32 retains both one- and four-I/O-thread configurations
  under the same total affinity. The scenario records the choice and passes it
  to the adapter, which reads it back from the owned server.
- Sync durable changing-write uses real state transitions and fresh data on the
  workspace filesystem. Final state is checked before and after clean reopen.
  It is not a claim of power-loss durability or generic cross-engine transaction
  rollback equivalence.
- The Sync tier has no automatic compaction: no Nazo checkpoint is invoked;
  Kevy uses its manual reaper and the durable write workloads do not call the
  `tick` that evaluates its rewrite policy; server automatic AOF rewriting is
  explicitly disabled and read back. This avoids unaccounted rewrite-child CPU
  or memory. It makes no log-growth or compaction-cost performance claim.
- On timeout, the runner signals a newly created process group containing only
  its benchmark and disposable server. This is the appropriate scope for cleanup.
  An already-exited group is handled through a specific `ProcessLookupError`
  catch, while output is still collected and the timeout retained.
  Raw stdout, stderr, exit status and timeout status are recorded before semantic
  acceptance. Partial streams remain in `/tmp` if the suite stops.

## Remaining interpretation limits

1. **Server tuning:** pipeline depth 32 and the two I/O-thread counts are useful
   deployment controls, not a proof that every possible server tuning has been
   exhausted. Keep both configurations and say which was used for each reported
   comparison. The initial review found only the one-thread setting; the runner
   subsequently added the four-thread setting before formal measurement.

2. **Tail admission:** each latency row must be checked for at least 100,000
   individual samples, or 100,000 whole-batch samples in the pipeline tier. A
   predeclared eight-second server pass does not guarantee that count, especially
   a one-worker churn pair requiring two round trips. Preserve deficient rows
   and keep normalized P99.9 unavailable; the retained raw HDR quantile is not
   an admissible substitute. Repetition-level aggregate claims need three
   eligible repeats. Qualification's tiny latency checks validate histogram
   reconstruction only and are not eligible performance tails.

3. **Timeout cleanup:** static inspection verifies the own-session/process-group
   scope and the already-exited-group race handling. It is not a dynamically
   injected timeout test. A timeout remains a failed observation, even if all
   processes exited just before the cleanup signal.

4. **Resource failure:** the free-space check precedes each run. It is not a
   reservation against other workspace users. If ENOSPC occurs, retain the
   failure, stop or wait, and preserve the true durable filesystem. Do not move
   database files to the build tmpfs. Successful completion of a subset is not
   completion of the declared matrix.

5. **Aggregation:** recompute operation totals, actual mix, wall/CPU denominators
   and quantiles from retained records. HDR bucket upper bounds and counts allow
   independent reconstruction at the declared three-significant-digit precision.
   Throughput must come from the uninstrumented pass; pipeline latency is whole
   batch completion and must not be divided by depth. Summed client/server RSS or
   PSS includes harness data and runtime state; use the recorded baselines and
   role breakdown instead of labelling that total as net engine storage.

These recommendations do not require changes to the frozen benchmark source.
The TTL matrix remains the deliberately restricted safely-live contract with
maintenance charged; it does not establish expired-population reclamation cost,
deadline-boundary equivalence or long-running allocator stability. Closed-loop
latency does not establish fixed-arrival queueing SLOs. Those limits must survive
the final synthesis even if every planned row completes successfully.
