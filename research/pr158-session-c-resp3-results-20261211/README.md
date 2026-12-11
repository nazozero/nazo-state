# Session C: RESP3 spans counterexample and CI evidence

## Decision

**Hold candidate `3226f1cd42d45da09893312179d9f5096c01143a`.** Its ordinary product CI passed, but an independently checked allocation gate found a real increase in peak live requested bytes. The prepared TCP performance panel has not run. This evidence does not support a throughput, CPU, P99 or general memory improvement.

| Object | Exact identity and observed result |
|---|---|
| Original parent | `3207c15d75d926846fde6d3e368d4de81a4dca3d` |
| Product | `3226f1cd42d45da09893312179d9f5096c01143a`; [CI 48801582846](https://github.com/nazozero/nazo-state/actions/runs/48801582846) succeeded, two actual jobs and two skipped jobs |
| Mechanism research | `2643ea84c68bef6f5701f03e0e54f509df3a4909`; [run 48805063131](https://github.com/nazozero/nazo-state/actions/runs/48805063131) fully executed and deliberately returned `completed_counterexample`, exit 2 |
| Separate research CI | [48805062963](https://github.com/nazozero/nazo-state/actions/runs/48805062963) stopped at source identity: 19 research/workflow files were absent from its manifest |

All 26 exact module tests passed. The original ledger contains 264 data rows: 22 cases, two prefix feeding schedules, two implementations and three ownership stages. An independent script recomputed 5,982 consistency checks without importing the run's analyzer. A separate archive audit passed 1,484 checks.

## What the negative result establishes

Over 44 paired paths, the candidate's peak was higher in 28, equal in 16, and lower in none. The ordinary GET API control accounts for two of the higher paths: actual extended request shapes were higher in **26 of 42** paths. Ordinary TCP commands do not take this fallback.

| Extended request | Parent peak | Candidate peak | Increase |
|---|---:|---:|---:|
| 65 arguments, one 64 KiB payload | 138,566 B | 140,614 B | 2,048 B |
| 513 arguments, one 1 MiB payload | 2,154,828 B | 2,171,212 B | 16,384 B |
| 4,096 arguments, one 1 MiB payload | 2,228,558 B | 2,294,094 B | 65,536 B |

Allocation/reallocation call counts and cumulative requested bytes were identical at matched final ownership stages. All ready-for-command live-byte totals matched, and every final release returned to zero. The change moved span allocation earlier, while the decoded Frame vector was still alive. Removing a parser pass therefore increased overlap without removing the payload copy.

These are requested allocation-layout bytes, not RSS, allocator usable bytes, fragmentation or unobservable internal realloc overlap. The feeding schedules are deterministic geometry checks, not independent statistical repetitions. In several small n513 cases the 16 KiB schedule made only a single call because the complete input was shorter than the step.

## Build and validation scope

The mechanism gate used a real eight-feature O0 core, complete original and candidate codec modules, O0 module tests and an O3 allocation probe. It did not execute Connection or a TCP service. Actual core feature/profile fields are in Cargo JSON; core LTO/CGU comes from recorded configuration, because that build did not use verbose rustc logging.

Product CI separately includes the three newly added normalization tests. Its release command uses the frozen ThinLTO profile with **service CGU128 override**, not default service CGU1. The original logs, stage boundaries and skipped gates are preserved.

The research CI's manifest omission is a separate packaging failure. Its original failure logs and a strictly constrained, **unapplied** repair proposal are retained. No rerun was used to hide either this error or the allocation counterexample. This results commit also registers previously omitted framing evidence and this new evidence in its own source manifest; it does not modify production source.

## Complete evidence and reproduction

`resp3-spans-evidence-20261211.tar.xz` contains all **207 files / 5,341,408 uncompressed bytes** of the frozen evidence package, including its inventory and detached checksum. The archive is 499,284 bytes, SHA256:

`5ffb569e80cc5fc19a32382ba80b600b87f0695d197f862863e7208e1c4e1b78`

It includes the exact original gate ZIP, all 160 original members, five complete job logs, independent audit code and reports, source snapshots, and both the original diagnostic parser failure and its narrowly corrected successor. ELF, rlib and dependency binary bodies were excluded by the original run; retained hashes are not represented as rehashable binary contents.

Run `python3 verify_evidence.py` in this directory to verify every archived file without executing archived code. `artifact-manifest.json` lists all members. After extraction, `evidence/README.md` explains the full package; the same text is available here as `evidence-report.md`. The browsing copies `independent-summary.json`, `pair-lifecycle.json` and `ci-review.json` are exact bytes from that package.

Successor consuming-Vec variants and any later TCP measurements belong to separate source identities and evidence. They do not replace these observations.
