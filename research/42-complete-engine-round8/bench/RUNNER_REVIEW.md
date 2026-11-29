# External campaign admission and runner review

This is a static review of the campaign configuration and failure handling. It
does not add performance observations. The reviewed `run_external.py` snapshot
has SHA-256
`f42742d8367b997e05d6c1f8e3569d6bafb0789d7a9693c4a897b131de7a0d89`.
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
| `/tmp/nazo42-r8-external-target/release/nazo-complete-r8-bench` | `bb4f4403f8b7b268086ecbed848978c16389a387b3dcce10abb0a1e690488b66` |
| `qualification-final.json` | `0a59453a93decfe630fc455ea31d184d06b67eea180bd00510e4246fa9d8ad6e` |
| `src/main.rs` | `b873fb7386a3b99b66017cecae877cf4506a7dbfe977ef4993f42287a18fef84` |
| `src/config.rs` | `1bb4b81db246aa6c90d61302bd962306a5ec026a2b08f0ff5237b50652bde5bf` |
| `src/engines.rs` | `a5d0c485c93600c4936846048eac01bfc3b3b6b297efc5b363551c76ea72cf96` |
| `src/resp.rs` | `b2327535505a35f5969e6df00821b1d27d48f4543cb862042c6c1ede36732125` |

`build-final.json` records the complete source map before and after compilation,
the compiler, commands and qualification identity. `qualification-final.json`
records each command, configuration, exit status, terminal oracle, reopen oracle,
actual operation mix and HDR reconstruction outcome. The earlier Redis clean
reopen `LOADING` failure remains in `qualification-loading-failure.json.gz`; its
startup-only readiness fix is documented in `QUALIFICATION_FIX.md`. It was not
discarded or represented as a performance result.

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
- Sync durable changing-write uses real state transitions and fresh data on the
  workspace filesystem. Final state is checked before and after clean reopen.
  It is not a claim of power-loss durability or generic cross-engine transaction
  rollback equivalence.
- On timeout, the runner signals a newly created process group containing only
  its benchmark and disposable server. This is the appropriate scope for cleanup.
  Raw stdout, stderr, exit status and timeout status are recorded before semantic
  acceptance. Partial streams remain in `/tmp` if the suite stops.

## Remaining limits and small runner recommendations

1. **Server tuning:** the reviewed pipeline suite sets `io_threads=1` in every
   run. Pipeline depth 32 is a useful deployment control, but it does not by
   itself establish the strongest available server reference. A separately
   labelled four-I/O-thread control under the same total CPU affinity would
   expose this choice. Keep the one-thread result rather than replacing it after
   seeing performance. The final report must say which configurations were run.

2. **Tail admission:** each latency row must be checked for at least 100,000
   individual samples, or 100,000 whole-batch samples in the pipeline tier. A
   predeclared eight-second server pass does not guarantee that count, especially
   a one-worker churn pair requiring two round trips. Preserve deficient rows
   and keep normalized P99.9 unavailable; the retained raw HDR quantile is not
   an admissible substitute. Repetition-level aggregate claims need three
   eligible repeats. Qualification's tiny latency checks validate histogram
   reconstruction only and are not eligible performance tails.

3. **Timeout race:** `killpg` can raise `ProcessLookupError` if the entire process
   group exits after `TimeoutExpired` but before the signal. Catch that specific
   exception, then still collect output and retain the timed-out row. Do not
   suppress permission or unrelated errors.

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
