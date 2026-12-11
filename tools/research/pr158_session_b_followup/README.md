# PR #158 — Session B targeted follow-up

This branch repeats the specific unresolved observations from the first real
Session B study and evaluates one inline annotation. Session A remains the
integration owner. No performance acceptance is implied by this configuration.

Branch: `research/pr158-session-b-followup-benchmark-20261211`.
Workflow: `.github/workflows/session-b-followup-study.yml`.

## Frozen evidence being followed up

The original study is [run 48764764701](https://github.com/nazozero/nazo-state/actions/runs/48764764701),
at commit `842b5bf006f5b744da26f079663ae3074ea21950`.
The downloaded original ZIP SHA-256 is
`0cde5a7b117900dc3f583f10f2dcc16dd8b16a77cbb9bd3d65d62dbefdd792ea`.
The complete 1,380 performance cells, 12 allocation cells, six correctness
observations, unfavorable measurements and limitations remain evidence.
This run does not overwrite, delete, correct or silently replace them.

Three concrete questions determine the restricted schedule:

1. Original Sync positive-pop cells had only 11–67 P16 latency samples.
   A/A throughput drift reached 1.1531 and 0.8578. The unfavorable MIN k8
   observation was throughput 0.95932 and P99 1.59366. Longer independent
   observations are needed before a Sync performance conclusion.
2. Original ordinary Native range k128 throughput was 0.95251, CPU 1.04985
   and cycle P99 1.07913, with five of six throughput pairs unfavorable;
   its A/A checks passed. Mixed50 was slightly unfavorable in all six pairs
   (throughput 0.99416, CPU 1.00591). These cases must be retained and repeated.
3. The new candidate adds one `#[inline]` annotation. It must be isolated
   against the exact skip parent while retaining wrapped large-value cases,
   ordinary range cases and the complete existing general-control suite.

## Exact source inputs

| Role | Commit | Git tree |
| --- | --- | --- |
| baseline | `3207c15d75d926846fde6d3e368d4de81a4dca3d` | `c91a238e945668baa3a291efc6ee47609bcacc4b` |
| pop | `9282c53e288455277cdcaee80ec9246690f9c3bf` | `314b4dba5aea00605f5f5cb8b1f57aa0572b0999` |
| skip | `ab91cbfbacecb87ceab32cf4c63e83002dab3a88` | `8e5f00e44b3cb30480d318313fb14091c094c679` |
| inline | `3da253a6f352051182f43bd6b0ebd0c2ad52830b` | `d811cc7dec0a89437407ce9816f756152e1d8d67` |

The inline commit's sole parent is the skip commit. Full SHA/tree validation,
clean source snapshots before and after each build and immutable copied
artifacts remain mandatory. The first baseline build and all later builds use
the same source directory and private target directory, not alternate checkout
paths. The workflow intentionally retains the original output root
`$RUNNER_TEMP/pr158-session-b-study`; it runs on a fresh dedicated hosted
runner with a separate concurrency group. Source compilation therefore uses
the same declared path structure as the first study, including
`$RUNNER_TEMP/pr158-session-b-study/worktrees/source`. Actual absolute paths
and artifact hashes are recorded; identical machine performance is not assumed.

All four builds use Rust 1.100.0 and the same locked complete default service:
O3, LTO off, debug 0 and 128 codegen units for all packages, two build jobs,
incremental compilation disabled. Core features are fixed-clock, json,
key-watch, persistence, probabilistic, search, timeseries and vector. Service
features are default, probabilistic, sentinel, timeseries and vector.
This remains the bounded experiment profile, not the repository ThinLTO profile.

## Restricted matrix

| Stage | Adjacent source comparison | Cases | Requested time/cell | A/A + A/B cells |
| --- | --- | --- | ---: | ---: |
| pop_sync | baseline → pop | Sync P16 MIN/MAX × k8/k128 | 5,000ms | 80 |
| skip_repeat | pop → skip | Native ordinary range k8/k128 | 2,000ms | 40 |
| skip_repeat | pop → skip | Native GET + mixed50 | 2,000ms | 40 |
| skip_inline | skip → inline | Native list-current: 10 cases | 800ms | 200 |
| skip_inline | skip → inline | Native control: queue8/GET/SET/mixed50 | 800ms | 80 |
| skip_inline | skip → inline | TCP Memory list: 10 cases, P16 | 800ms | 200 |

Total: **640 performance cells**, **944 seconds of requested timed intervals**
(400 + 160 + 384 seconds), **nine candidate correctness exercises** and
**zero allocation measurement cells**. Every candidate still runs Memory,
Write and Sync correctness with RESP2/3 and acknowledged crash/reopen checks
in the durable modes. Existing allocation diagnostics are not rerun; the
unchanged build script still freezes its separate allocation-counting ELF.
No new allocation result is inferred.

Every performance panel runs four adjacent same-ELF A/A pairs immediately
before six A/B pairs. Seed 158, fixed case-index parity and alternating order
produce two AB/two BA pairs for each A/A case and three AB/three BA for each
A/B case. Filtering uses existing runner selectors; it does not change driver
operations, timing loops, return verification, histogram geometry or summaries.
Native keeps one complete cycle per latency sample. TCP keeps P16 cycles.

Sync positive-pop has a predeclared 256MiB WAL budget and 100,000-batch maximum.
The unchanged probe derives a conservative smaller durable cap if necessary.
Five seconds does not guarantee 100 samples or stable tails: every actual
sample count, cap, shortened interval and unfavorable observation remains
recorded and qualified. A/A throughput/CPU bounds stay 0.95–1.05; P99 stays
0.85–1.15 with the existing tail-resolution checks. A/A qualification does
not remove cells, stop A/B, subtract drift or decide adoption.

No Write performance or Write/Sync list performance panel is repeated here.
The successful wrapped-list findings and original capped Write k128 pop
observations remain in the first study; they are not relabeled as this run.

## Unchanged measurement implementation

The following seven files are copied byte for byte from the first frozen study:

- `build.py`
- `run_native.py`
- `native_probe.rs`
- `run_tcp.py`
- `tcp_probe.py`
- `wire_probe.rs`
- `wire_measure.py`

Only `ci_study.py` receives configuration and parameter forwarding changes:
the four refs, selected case catalogs, per-panel duration/WAL/pipeline settings
and the empty allocation schedule. Every runner's summary and raw schema
remain unchanged. The outer declaration now records authoritative per-panel
parameters; an offline analyzer must read those selectors and durations and
validate this new orchestrator hash rather than assume the original 400ms
complete-matrix plan.

The 52-minute monotonic study budget and 55-minute job timeout remain. Build,
setup, correctness, recovery and evidence verification add to the 944-second
requested timing sum. Any exhausted budget fails explicitly; the schedule
is never silently shortened. All text evidence is uploaded on success and
failure, including server/wire logs below failed store directories. Executables,
dependency copies and source worktrees are excluded from the text artifact.

Plan inspection starts no subprocess:

```sh
python3 tools/research/pr158_session_b_followup/ci_study.py \
  --repo . --output /tmp/session-b-followup-plan-only --plan-only
```

Results must be interpreted within each same-run adjacent comparison. They
must not be pooled with a different hosted runner's absolute throughput or
latency, and a favorable follow-up cannot erase the first run's counterexamples.
