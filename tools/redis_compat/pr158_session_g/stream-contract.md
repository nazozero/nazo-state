# Session G — HLL stream complete-panel contract

This experiment is enabled after the exact candidate's correctness job completed
successfully. This study has not yet executed a build or measurement, and the
candidate has no new performance acceptance. The machine-readable contract is
`stream-contract.json`. A static preflight is not correctness or performance
evidence. The original `cloud.py`, `build.py`, `run.py`, `durability.py`, driver
and WAL proof are unchanged from cf95; their sizes and SHA256 values are pinned.

## Products and source identity

Baseline is exact commit `3207c15d75d926846fde6d3e368d4de81a4dca3d`, tree
`c91a238e945668baa3a291efc6ee47609bcacc4b`. The new candidate is
`7ad07880cfc1fae6214840613ccb15e5967c8adf`, tree
`aaf5110d10631e5b1c809465c834d5833f45ddb5`, a direct child of that baseline.
The local prepublication commit `0a817245c474e547a91ad668da067905bcd117a1`
has exactly the same tree and baseline parent, independently checked from both
native Git objects during preparation; only the published exact commit is built.
The unpublished local object need not exist on a hosted runner. If absent,
preflight explicitly reports that its mapping was not rechecked there; the
published commit/tree/parent remain mandatory live Git checks. Its seven changed paths are enumerated in the JSON contract. Production changes
are confined to `src/native/hyperloglog.rs` and the new private `count.rs`;
the other paths are differential tests, static research records and the original
source manifest. The public decode/encoded/estimate and mutation/merge bodies
remain unchanged. The committed differential/persistence tests are covered by
the successful exact-candidate no-default, persistence and full-workspace /
all-features correctness steps. This agent performed no local product execution.

Both arms use native Git checkouts of their exact committed heads, at the same
absolute `OUTPUT/source` build path. Each full checkout must pass its original
complete source-manifest check and remain clean. No e87 or ba452 overlay is
applied. No source manifest is regenerated to accommodate a sparse checkout.
The builder cleans both first-party packages before each arm, shares only the
private dependency target, and records every actual Cargo artifact and link
command. Original build receipts stay unmodified. After building, a native
`git worktree move` preserves each arm at its declared `frozen-source-*` path;
the separate relocation record makes the original absolute build path explicit.

The full service union, Rust/Cargo 1.100.0 on x86_64 Linux, O3, LTO off, debug 0,
128 codegen units and two build jobs are mandatory. Driver SHA256 is
`1068c4c3392a9737c6031b34d447265da477571333227a1b0c9080e6bca0ca15`.
Frozen ELF bytes are verified before use. Exact feature sets are in the JSON.
No feature-reduced parent or cross-configuration result is substituted.

## Fixed measurement panel

For each of Native, EmbeddedCommands and TCP, run the following in this order:

| Mode | Workloads |
| --- | --- |
| Memory | HLL cached dense, cached sparse, refresh, PFADD existing, missing; KV GET; KV SET |
| Write | HLL refresh; KV SET |
| Sync | HLL refresh; KV SET |

This is 33 cells. Each cell receives six balanced A/A pairs at 1 second per
invocation. Only a valid A/A cell receives six A/B pairs at 3 seconds. The fixed
seed is 15807 and the role order is BA, AB, AB, BA, BA, AB, where A is control and
B is candidate. A/A uses the baseline manifest for both roles. Each performance
invocation has four warmup batches, at least 1,000 samples, at most 100,000,000
samples, a 15-second extension cap, and the original 90-second barrier timeout.
The existing 240-second stage timeout and 6,600-second total command budget
remain. The two full builds each have a 1,200-second cap. The theoretical sum of
all per-invocation maxima exceeds the global budget; exhaustion is preserved as
incomplete, never relabeled as a complete panel.

A/A paired median bounds remain throughput/CPU/RSS/PSS 0.95–1.05 and P99
0.85–1.15, inclusive. No calibration subtraction, discarded pair, unknown-value
imputation or threshold change is permitted. Each cell preserves all original
rows and histograms. The wrapper independently recomputes the six pair ratios
and medians, including unknown CPU values, and checks the original validity and
A/A decision. It never overrides the old runner's raw output or summary.

The original functional smoke and independent Write/Sync durability checks run
for both complete source arms before measurement. Smoke is explicitly untimed
correctness evidence; its 1 ms request and possible zero CPU delta do not enter
the performance panel. The repaired `run.py` is pinned, not the older shared
runner that divided by zero for such smoke observations. Every persistent
measurement retains its ordinary WAL bound check and reopen oracle.

The unchanged source-v1 proof applies to the same fixed driver and unchanged
storage, command and persistence bodies. HLL refresh and KV SET reserve 1 MiB
for setup and 256 bytes per complete batch, within a 512 MiB WAL budget; after
four warmup batches this permits at most 2,093,052 measured batches. The HLL
semantic obligation is that the new path emits the same canonical replacement
and Put/Keep decisions; committed parent-oracle tests and actual WAL/reopen
checks must verify this. A static declaration alone does not prove that
obligation. The exact storage/command blob or tree identities are checked
before execution and retained in the static preflight receipt.

An invalid A/A preserves all six pairs and skips only that cell's A/B, recording
the reason; the remaining predeclared cells continue. Identity, oracle or
process failures abort while retaining partial evidence. No automatic retry or
candidate acceptance is scheduled. Review eligibility requires every cell to
be valid, no median regression beyond the unchanged tolerances, and a declared
cached dense/sparse primary improvement. All negative and unresolved cells
remain material. P99 is batch latency, TCP CPU is server CPU, cloud co-tenancy
is not ruled out, and a clean reopen is not proof of power-loss durability.

## Inherited failures remain evidence

The e87 and restored ba452 candidates remain held. Existing artifact IDs,
digests and adverse results are recorded in the JSON contract, including the
restored Commands refresh throughput of about 0.840661× Memory and 0.870494×
Write, Native ordinary-path PSS regressions, and six unresolved Sync A/A cells.
Those experiments are not rerun, pooled, downloaded again or rearchived here.
The new private streaming histogram/canonical path is a separate hypothesis.

## Preparation and exact commands

The workflow is restricted to
`research/pr158-session-g-hll-stream-study-20261211`. At 2026-12-11 15:59:24 UTC,
GitHub reported correctness job
[150096949718](https://github.com/nazozero/nazo-state/actions/runs/48817469548/job/150096949718)
as `completed/success`. The independently fetched run metadata identified exact
head `7ad07880cfc1fae6214840613ccb15e5967c8adf`, attempt 1. The contract records
this **job-scoped** evidence and enables execution. The same observation also
reported release job 150096950514 and the overall run as completed/success;
those statuses are separate observations and are not substituted for correctness.

The controller refuses execution without a bound exact candidate, an enabled
contract, completed/success correctness-job evidence with its precise job URL,
or a GitHub-hosted Actions environment. It does not query the CI URL itself;
root's independently verified metadata receipt is the trust boundary. Publication
of this enabled study revision may start the isolated hosted panel. No result or
acceptance is implied by enablement. Changes preserve all frozen measurement,
profile, source and failure-policy fields.
Static preparation, permitted locally without builds or workloads:

```sh
python3 tools/redis_compat/pr158_session_g/stream_preflight.py \
  --allow-preparation --output /ABSOLUTE/EXTERNAL/stream-static-preflight.json
python3 tools/redis_compat/pr158_session_g/stream_cloud.py \
  --repo "$PWD" --output /ABSOLUTE/EXTERNAL/new-stream-plan
```

Hosted execution after the exact CI evidence and enablement are committed:

```sh
python3 tools/redis_compat/pr158_session_g/stream_preflight.py \
  --output "$RUNNER_TEMP/pr158-session-g-hll-stream-preflight.json"
python3 tools/redis_compat/pr158_session_g/stream_cloud.py \
  --repo "$GITHUB_WORKSPACE" \
  --output "$RUNNER_TEMP/pr158-session-g-full-hll-stream" --execute \
  --cargo "$(rustup which --toolchain 1.100.0 cargo)" \
  --rustc "$(rustup which --toolchain 1.100.0 rustc)"
```

Each output path must be new. The workflow uploads all raw results, histograms,
logs, original source/build manifests, Cargo metadata, contract and harness on
success or failure, including explicit skipped and unfinished declarations.
Reproducible source worktrees, target directory and executable copies are
excluded; their immutable commit/manifest/link/ELF identities remain. Existing
artifact archives are never included. The original artifact is the sole raw
result archive; subsequent reviews can add small derived summaries.
