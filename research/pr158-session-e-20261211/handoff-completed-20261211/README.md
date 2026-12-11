# Session E: completed capability handoff evidence

This addendum closes the previously incomplete readback of [GitHub Actions run 48772573891, attempt 1](https://github.com/nazozero/nazo-state/actions/runs/48772573891). Workflow source is `005b8217fb04791028932938a4da4517986ce6aa`. The run finished at **2026-12-11 19:56:43 Asia/Shanghai** with overall `failure`: parent and raw-fix fail shared assertions, while scope-fix completes successfully. This addendum only reads, verifies and archives those completed observations. No workflow, compiler, product, test fixture or workload was rerun.

## Exact product sources and outcomes

| Role | Commit | Tree | Shared function/configuration instances | Clean handoff phases |
|---|---|---|---|---|
| parent | `40b63f412de611650317d11cb926f18494232383` | `1e927e7bac685df8005720b41ec3769ae71969fb` | 10 pass / 34 fail | 6/6 pass |
| raw_fix | `a98c02bc17a13e91c0667c4d1d1b6aa564b7cc6a` | `e6d7b01bc9281c26193b73c5f6eb20a9b9036d44` | 26 pass / 18 fail | 6/6 pass |
| scope_fix | `07a1ad5e3d4621da5670b8f2b277a92c38d5a213` | `9acd9c4747911488a8b84e4f287dd3430408929c` | **44 pass / 0 fail** | **6/6 pass** |

Every role runs all eight common suite/feature combinations, with zero ignored or filtered tests. All original passing and failed stdout, stderr and result records are retained. A failed test function may stop before later inner subcases; these are function/configuration counts, not a claim that all inner cases ran.

| Common suite | Parent reduced / union pass-fail | Raw fix reduced / union pass-fail | Scope fix reduced / union pass-fail |
|---|---|---|---|
| Raw catalog, 7 tests | 3-4 / 0-7 | 7-0 / 7-0 | 7-0 / 7-0 |
| List admission, 2 tests | 0-2 / 2-0 | 2-0 / 2-0 | 2-0 / 2-0 |
| Scope comparison, 3 tests | 2-1 / 1-2 | 2-1 / 2-1 | 3-0 / 3-0 |
| Retained expiry, 10 tests | 1-9 / 1-9 | 2-8 / 2-8 | 10-0 / 10-0 |

Scope-fix records 24 complete scope observations: live, physically deleted and expired-retained catalog cases, each crossed with reduced/union, RESP2/3 and the two existing operation routes. All eight expired-retained observations preserve document bytes, metadata and catalog. Parent and raw-fix retain their unfavorable observations: raw-fix repairs the raw-catalog and List suites but still fails the expired-scope boundary. Their scope logs contain 18 and 20 observations respectively because assertions stop subsequent inner cases. The verifier retains and recounts these failures.

## Actual feature/profile identity

Raw Cargo JSON is retained for all nine builds. The offline verifier selects real core/service artifacts and checks their feature sets and profiles against the original build manifests. The correctness profile is O0, debug 0, LTO off, CGU 128, debug assertions and overflow checks on, Rust 1.100.0. These are correctness observations, not performance measurements.

| Closure | Core features | Service features |
|---|---|---|
| full | fixed-clock, json, key-watch, persistence, probabilistic, search, timeseries, vector | default, json, probabilistic, search, sentinel, timeseries, vector |
| reduced | fixed-clock, key-watch, persistence, probabilistic, timeseries, vector | probabilistic, sentinel, timeseries, vector |
| union | fixed-clock, json, key-watch, persistence, probabilistic, search, timeseries, vector | probabilistic, sentinel, timeseries, vector |

The original complete tracked-source maps before/after each build and at finalization are retained and compared. Every role has the same four shared-oracle digests and handoff-driver digest. The preceding archive audit rehashed those source members directly from each original ZIP; this compact addendum retains the resulting digest receipts and original declarations/manifests, while leaving the product-executing fixture sources in the original artifacts.

## Persistence scope

Every role completes Write and Sync full-to-reduced-to-full chains: six phase processes, six checkpoints and four actual reopen transitions. Each role has **172 exact RESP command/reply observations**, six phase acknowledgments followed by `done(store_closed)` and process exit 0. Across all roles this is 516 commands, 18 phase/checkpoint records and 12 reopen transitions.

At both reopen boundaries, the first raw snapshot equals the preceding manifest before queries can repair anything. Each nonempty snapshot has 12 rows, including seven Search metadata rows. Absolute expirations remain equal across each chain. The verifier independently reconstructs the only permitted reduced-phase changes: one ordinary string value and two NOEVICT flags. All other bytes, key sets, catalog/projection rows and deadlines are preserved. Final full phases verify restored queries and real indexed Hash/JSON updates.

The handoff fixture uses RESP2 EmbeddedCommands/native reads, a future expiry deadline, ordinary checkpoints and clean process closure. It does **not** establish TCP or cross-node handoff, union-flavor process handoff, crash/SIGKILL/power-loss durability or performance. All versions pass this normal handoff fixture; the separate expired-scope suites distinguish the correctness issue.

## Integration meaning

The missing shared-admission and clean-handoff evidence is complete for exact scope-fix `07a1ad5e`. Preserve both the raw ownership/List fixes and the scope fix in integration; `a98c02bc` alone is insufficient. The failed parent/raw-fix observations remain part of the evidence. This addendum does not certify later Search/public-JSON feature changes or a new integration SHA. Those sources need their own correctness gate before an ordinary-storage performance study is attributed to them.

## Standalone offline verification

Place these files together, then run:

```sh
python3 verify.py
```

Only Python's standard library is needed. The verifier hashes the new archive and all 220 retained members, checks exact membership and embedded provenance, validates product heads/source maps, parses actual Cargo feature/profile records, recounts every libtest result and failure name, and independently validates handoff event/reply/snapshot accounting. It reads the archive directly without extracting paths and starts no subprocess or network request. `verification.json` is the saved successful output of this offline check.

`handoff-completed-evidence.tar.xz` is a **new byte-preserving selection**, not an original GitHub ZIP. It retains 18,715,355 uncompressed bytes in 281,536 compressed bytes. `manifest.json` and the archive's `PROVENANCE.json` identify each selected member's original artifact, path, length and SHA-256. Selected original-member bytes are unchanged; archive-container bytes and hashes are intentionally different.

New archive SHA-256:

```text
256dc927bc9b4cce5eab8059de4c7546b772da1ddd0954ec5a9c235b53152585
```

| Original artifact | ID | Original ZIP SHA-256 |
|---|---|---|
| parent | 16518633114 | `1e3376c7d13e168f1a3ace0c48c9e9ae4bd958a604ba24cfc6e5d959b30dfac0` |
| raw_fix | 16518370495 | `e13c3e5aa0d873be4597d9852956f084a7331e4d20f606dd57f5a42f82e06a00` |
| scope_fix | 16518428013 | `f1504c039e901593010f78c5ad8761967eb70734317fc6e112d4ffade6e52ea6` |

The new archive includes the original selected test and handoff records, actual Cargo JSON, build/source manifests, saved GitHub run/job/artifact metadata and original decoded job-log text, plus clearly separated derived audit JSON. Verbose compiler logs, duplicate stored datasets and fixture sources remain in the original ZIPs. ELF/dependency bytes were absent even from the original downloadable artifacts; recorded binary hashes cannot be independently rehashed as executable bytes here. No original failure is replaced by the successful offline verification.
