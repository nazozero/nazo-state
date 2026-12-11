# PR158 Lua CI builder — session D

> 2026-12-11 continuation correction: the later CPU/startup section's historical
> "32 TCP shards" description is incorrect. The frozen launch argument `32`
> is the connection limit. TCP stores use `default_shard_count()` (8 for one
> available CPU, otherwise 256), and the raw driver reports TCP shards as null.
> The paired launch contract is unchanged. See `results-20261211.md`; the
> historical source-only/status descriptions below are retained as written.

`lua_remote_ci.py` is ready for a remote build attempt. This delivery was only
statically reviewed: the builder and its generated Python sources passed AST
parsing; the generated Rust startup probe passed rustfmt parsing. A second
review found no blocking ownership, invocation, identity or lifecycle problem.
No builder, compilation, benchmark, push or workflow was run during delivery.

## Minimal workflow invocation

Use one Linux runner per matrix entry (`hooks`, `lifecycle`, `bootstrap`).
Install Rust/Cargo **1.100.0** and Python **3.11 or newer** first. The repository
must already contain the frozen parent and the exact candidate commit; use
`fetch-depth: 0` or explicitly fetch those commits in the workflow.

```bash
python3 tools/redis_compat/lua_remote_ci.py \
  --repository "$GITHUB_WORKSPACE" \
  --candidate "$CANDIDATE_SHA" \
  --label "$STUDY" \
  --output "$RUNNER_TEMP/lua-evidence-$STUDY" \
  --driver-source "$GITHUB_WORKSPACE/crates/nazo-state-server/examples/lua_path_bench.rs" \
  --runner-source "$GITHUB_WORKSPACE/tools/redis_compat/lua_research.py" \
  --analyzer-source "$GITHUB_WORKSPACE/tools/redis_compat/lua_research_analyze.py"
```

The script itself can be placed elsewhere; the command above assumes the
workflow author copies it into `tools/redis_compat/`. All three common input
files must include the current histogram/CPU and inherited-lock protocol.
Neither the candidate nor parent checkout needs to contain the common driver.
The workflow uploads the evidence with `if: always()`, including
failed/incomplete cells and build logs. The six measured ELF files are retained
and hash-checked throughout each job, then excluded from the uploaded artifact
to keep the archive small. Their identities and complete build commands remain.

Default experiment:

| Panel order | Paths | Modes | Workloads |
| --- | --- | --- | --- |
| `aa-memory` | embedded, TCP | Memory | All eight common workloads |
| `aa-durable` | embedded, TCP | Write, Sync | `fcall_calls,eval_loop,get` |
| `ab-memory` | embedded, TCP | Memory | All eight common workloads |
| `ab-durable` | embedded, TCP | Write, Sync | `fcall_calls,eval_loop,get` |

Each case uses **3 blocks × at least 0.5 seconds and 1,000 samples**, with 32
verified warmup commands. Both the duration and sample lower bound apply.
`--blocks`, `--seconds`, `--min-samples`, `--warmup-samples`, `--modes`,
`--workloads` (Memory), and `--durable-workloads` can change the prospective
plan. No failed/adverse cell is replaced, filtered, or retried automatically.
The common runner's per-driver timeout remains 120 seconds.

`fcall_catalog` is also accepted as an explicit workload without changing the
eight-workload default. It requires the matching common driver version. For the
Selection study, use `--label selection --workloads
fcall_const,fcall_catalog,fcall_calls,get`; durable workloads keep their focused
default. The workflow integrator can insert the excluded-runtime/bounded-dump
correctness gate at the marked point after both identities are frozen and
checked, before any performance observation.

## Build and identity boundaries

- Parent is fixed to `3207c15d75d926846fde6d3e368d4de81a4dca3d`; candidate must
  be an explicit complete commit SHA.
- The builder creates a private checkout below `RUNNER_TEMP`. Parent and
  candidate use exactly the same absolute source and target directories.
  After freezing each role, its target is renamed to a retained directory;
  the next role builds into a fresh target at the original absolute path.
- Common driver and startup-probe sources use the same absolute path and
  SHA for both roles. Each is linked against that role's own service library.
  Parent/candidate driver ELF hashes may therefore differ.
- Runtime release settings are O3, LTO off, debug 0, CGU 128, incremental off.
  Cargo JSON artifacts retain actual features/profiles. A rustc wrapper
  retains actual compiler argv and verifies the selected runtime externs and
  server flags. O0 build-host variants remain separately identified.
- Default explicit functional features are `sentinel,vector,timeseries,probabilistic`,
  with Cargo defaults enabled and Lua provided by the frozen tree. The actual
  artifact feature/profile/dependency signature and Cargo.lock must match
  between roles; otherwise the comparison stops with retained evidence.
- Both server/driver/startup ELF sets are frozen and hashed. Their hashes
  are verified before and after panels. Commit/tree IDs, clean-source checks,
  candidate diff, Cargo.lock, all common sources, commands, Cargo JSONL,
  compiler argv, artifact hashes and moved dependency locations are retained.
- The builder never deletes old evidence or unrelated caches. Workspace and
  output paths must be new. Retained target trees remain in the private
  workspace; the evidence artifact contains their identity records and the
  frozen executables needed for measurement.

## CPU, lock and startup

The builder uses the actual allowed Linux affinity. At least two logical CPUs
are required; one is reserved for the TCP driver and the remaining IDs are
passed explicitly for server/embedded execution. This works with noncontiguous
CPU IDs. Disjoint logical CPU sets do not themselves establish physical-core
isolation; raw cpuinfo and affinity are retained.

`RUNNER_TEMP/pr158-lua-heavy.lock` is held continuously over both builds,
freezes, startup observations, A/A, A/B and analysis. The lock descriptor is
passed through the adapter to the runner, which checks its inode. Other matrix
entries should be separate jobs/runners.

Three independent evidence categories are retained:

1. **Embedded construction:** a separate common public-API probe starts a
   fresh process and times store construction, `EmbeddedCommands` construction,
   connect and its first PING. It records raw process-CPU readings and RSS/PSS
   snapshots. It executes no Lua command. Default is three paired observations
   per mode in each A/A and A/B stage; no startup P99 is claimed.
2. **TCP startup:** the adapter preserves launch arguments while recording
   monotonic timestamps from before Popen through announcement parsing and a
   successful loopback connect. Complete server stdout/stderr and the raw
   post-ready smaps snapshot are saved separately for each TCP cell.
3. **Common driver cold/steady phases:** setup, one first target command after
   setup, warmup and steady-state histogram remain separate. FCALL setup has
   already loaded the function library. Cold command latency is not process or
   runtime construction, and no page-cache eviction is attempted.

The existing runner uses four embedded shards and 32 TCP shards. Within-path
parent/candidate settings match; cross-path differences do not isolate network
transport alone. The common embedded API is `command`.

All measurement raw data, exact latency histograms, raw CPU readings, host
counters, startup observations and available failure logs are retained. The
common driver's temporary WAL/store directories are not archived; orderly
Write/Sync reopen verification remains a separate correctness observation,
not crash or power-loss evidence.

## Outputs and failure behavior

`manifest.json` describes build identity and completion status. Per-role
`identity.json`, compiler/build logs, frozen `server`, `driver`, and `startup`
binaries live under `parent/` and `candidate/`. Common sources are frozen under
`common/`. Four performance panels, embedded startup JSONL, TCP startup folders,
and analyzer output remain distinct. On success, `evidence-sha256.json` hashes
the complete evidence directory as it existed before that inventory was written.

Any build/profile/source/binary/oracle/analysis failure stops subsequent work.
The failure is recorded without removing partial outputs. A busy runner-local
resource lock exits with code 75 before creating the workspace or evidence
directory. A fresh remote execution is still required to establish that this
source-only builder successfully compiles and runs the candidates.
