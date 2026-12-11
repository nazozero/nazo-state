# Session F: paired Cluster `healthy()` experiment

This research branch prepares one serial GitHub Actions job. It does not
change product sources on the branch. The measurement baseline is
`3207c15d75d926846fde6d3e368d4de81a4dca3d`; the candidate is that source plus
the exact `cluster-health.patch` hunk. The patch SHA256 is
`f6ac9919fcdaab12930b46fff70fd769ad1781c51de9f1e89cea3461af9978ee`.

The change replaces repeated per-slot owner failure lookups with a pass over
slot-bearing primaries. This study tests its performance on a stable healthy
cluster, with a runtime-disabled standalone control. It makes no failover
under load, durability-throughput, production-P99, or unconstrained-scaling
claim.

## Serial execution and source identity

`run_health_ci.py` creates a new detached measurement worktree, a separate
Cargo target directory, and separate output directories. It refuses existing
work/output roots. Parent and candidate use **the same absolute measurement
source path and the same Cargo target path** on one runner. Source starts
clean at the frozen baseline. After the parent has been built and copied,
only the pinned patch is applied. The actual source maps must differ only in
`crates/nazo-state-server/src/cluster.rs`; their core library bytes must match.

All steps are serial: source checks; static harness checks; locked dependency
fetch; complete parent build; patch; complete candidate build; one standalone
wire build; contract validation; A/A; gated A/B. No server is running while
Cargo/rustc runs. Build outputs are copied to distinct parent/candidate
directories and are never overwritten. The Cargo target may reuse its
dependency artifacts; frozen parent copies remain untouched.

`build_full.py` is session B's unmodified shared builder. Its SHA256 is
`d0d59c88a354dcf9017b60fe6651a5b4b965b540e684487b84947b406455cbfd`;
`build-origin.json` records the actual worktree origin, including that it was
untracked there. This branch does not pretend the builder was present in its
source commit. The wrapper validates the hash, freezes its own input copies,
and executes the frozen copy. No substitute builder is introduced.

A fresh Cargo home prevents inherited user Cargo configuration. Ancestor
Cargo configs are rejected. Dependencies are fetched once with `--locked`;
the B builder then uses `--offline --locked --release --freeze-deps` for both
arms. Rust 1.100.0 and the actual rustc/cargo ELF SHA values are recorded. The
profile is O3, LTO off, debug info 0 and global release CGU 128. Full core,
service and server-binary feature unions come from actual Cargo artifacts.
It is distinct from the older bounded build whose service CGU was 256.

`cluster_perf_receipts.py` accepts B's original manifest schema directly and
hashes every frozen library/proc-macro artifact. Exactly the explicit
core/service implementation outputs may differ between arm contracts; their
individual hashes are still checked. Every other frozen dependency hash,
Cargo.lock hash, feature union, artifact profile, compiler identity and
recorded compiler contract must match. This particular service-only wrapper
also requires the core library SHA to be identical. Original receipts are
retained verbatim; schema mismatches are rejected.

## Wire client and measurement

The unchanged `tools/redis_compat/pr158_performance/driver.rs` is compiled
once with `--cfg wire_only`, edition 2024, O3/off/debug0/CGU128, using only the
Rust standard library. Its independent `pr158-std-wire-v1` receipt records
the actual command, compiler, source SHA, ELF SHA, exit code and unchanged
source check. B's native-probe hash is never relabelled as a wire hash. Both
arms use the same wire ELF.

Cells cover standalone/Cluster × GET/MIX50 × default 1/4 clients, P16, native
Memory. Workloads use independent client keys in one `{f-bench}` slot. Three
fresh primaries cover all slots; exact owner/MOVED responses and topology
health are checked before and after measurement. Setup, warmup and initial
verification finish before all `ready` barriers. Service CPU/RSS/PSS end
samples are taken before releasing final-state verification. Histograms pool
batch counts and use nearest-rank upper bounds. One-client throughput uses
driver time; concurrent-client throughput uses the all-client barrier wall
interval, including scheduling overhead. Release skew is retained.

### Connection capacity before measurement

Every fresh fixture uses the native CLI connection limit of 128, independently
of CPU affinity. Before topology setup or any wire driver starts, every node
must return the exact RESP2 `CONFIG GET maxclients` value 128. The preflight
holds `max(selected client counts) + 1` connections on **each** node at the
same time, including one control connection. It performs two PING rounds on
every held connection, then closes them all before the fixture can proceed.
The same path applies to standalone and all three Cluster nodes, for every
A1/A2/A/B arm and client count. It does not change the shared wire driver,
measurement durations, or A/A gate.

Each cell retains `connection-capacity.json`: connection attempts and close
outcomes, original CONFIG/PING replies, request intent before transport I/O,
and any failure. A wrong capacity, transport failure, unexpected reply or
close error stops the cell before measurement. Synthetic static checks cover
the original 1/2-connection mistake, concurrent ownership, cleanup failures,
and all fixture arms; they do not claim that live TCP preflight has run.

## Fixed A/A validity gate

The protocol is aligned with session E's template, whose source paths and
SHA256 values are retained in `protocol-origin.json`. Only the small protocol
was shared; E's large harness was not copied.

Every case receives A/A 2 pairs, with one order each way, then A/B 4 pairs,
with two orders each way. After **all** A/A rows and before **any** A/B fixture
starts, the per-case median paired A2/A1 ratios must satisfy these inclusive
bounds:

| Metric | Allowed median paired ratio |
| --- | --- |
| Throughput | 0.95–1.05 |
| Total service CPU per command | 0.95–1.05 |
| P99 batch upper histogram bound | 0.85–1.15 |

Missing, zero, negative, nonfinite or duplicate measurements fail. The gate
is written to `aa-gate.json` before proceeding. Failure retains the A/A
measurements and prevents every A/B cell. There is no automatic retry,
threshold adjustment, pair trimming or A/A drift subtraction. A/A gates are
always active in `cluster_perf.py`, including direct use outside this wrapper.

## Constrained CI runner

CI explicitly supplies `--allow-cpu-sharing`. Logical CPU groups are kept
separate where possible; clients receive round-robin pins within the recorded
client group. CPU model, per-scenario client pins, logical/physical overlaps,
and available cgroup quota/cpuset/statistics are retained. Server worker counts
and masks stay identical across all arms. Four clients on fewer cores are
an observed constrained-runner workload, not four exclusive physical cores.
The workflow can explicitly select `1,2` or `1` instead; it never changes this
selection automatically after seeing a result. The normal runner defaults
remain strict 1/4-client placement unless sharing is explicitly enabled.

All CI timestamps are actual runner UTC, labelled `ci-runner`. The measurement
runner receives an explicit UTC anchor and advances it with monotonic elapsed
time; it does not silently read wall-clock time. The unmodified B builder has
a legacy field named `clock_tool_observation`; this wrapper passes a string
prefixed `ci-runner UTC` and writes a separate source-labelled clock receipt.
That field is not claimed to be an observation from the clock tool.

## Evidence and failure handling

The wrapper has a whole-study deadline; each subprocess has its own deadline
capped by remaining time. Subprocesses receive a dedicated process group so
timeouts/cancellation terminate cargo/rustc or runner/server/client descendants.
Original stdout/stderr, command arrays, timestamps and exit codes are retained
even on failure. Every retained output has a SHA256 inventory. The workflow
uploads artifacts with `if: always()` and does not auto-retry.

Upload includes original build/driver manifests, copied input scripts and
patches, actual candidate Git diff, compiler/source/contract receipts, A/A
gate, summaries, per-cell raw histograms, topology/wire traces, process lists,
CPU/RSS/PSS samples and logs. The huge frozen `deps` files may be excluded
from upload; they are **not deleted** before validation or measurement, and
their complete filenames/hashes remain in manifests and the file inventory.

`prior-correctness.json` and `prior-correctness/` retain the existing four
health oracle passes for both earlier local libtest variants, with original
receipt and log hashes. These are inherited evidence, not reruns. This study
does not claim those earlier test results were produced by the new performance
ELFs. Runtime performance numbers exist only after a successful actual job.

The workflow is `.github/workflows/pr158-session-f-health.yml`, restricted to
pushes on `research/pr158-session-f-cluster-health-20261211` or manual dispatch.
It has one job, no matrix, and non-cancelling workflow concurrency. Root session
F owns review, commit, push and execution; preparation did not launch Cargo,
servers, the workflow, or performance measurements.

## First actual run and corrected fixture

Run 48764712902 reached real A/A but stopped before four-client readiness because the runner passed CPU-mask length as the server connection limit. The corrected fixture uses 128 connections independently of affinity. The original incomplete evidence is retained in research/pr158-session-f/20261211/health-initial-failure; no A/B or gain was observed.
