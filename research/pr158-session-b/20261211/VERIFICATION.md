# Session B verification receipts — 2026-12-11

This archive contains correctness receipts and parent-only fixture preflights.
It does **not** establish candidate/parent performance acceptance. Original
records were copied unchanged, including their original absolute paths.
`SHA256SUMS` covers every archived file except the index itself.

## Source identity

| Role | Identity |
| --- | --- |
| Parent service and Native probe core | `3207c15d75d926846fde6d3e368d4de81a4dca3d`; tree `c91a238e945668baa3a291efc6ee47609bcacc4b` |
| Published sorted-set retained-run change | `9282c53e288455277cdcaee80ec9246690f9c3bf` |
| Published list skip change; CI head | `aae18d9307c137542d2d64cec96c275898ba2229` |
| Initial local unit-test build | `b49ee6a25bb2eeb06fe07afdc2b2fd759168d381` |
| Common single-read oracle tests | Local `26900eb411fa01ab5fa8108ea1adb76403888729` maps to canonical remote `351b628`; shared tree `c6e4349d3b9532cd7fcb78415df204af948024d2` |

The common-test publication mapping is supplied by the session coordinator;
the archived manifest retains its original local build identity. The initial
`b49ee6a` build and published `aae18d9` have no differences under `src/`,
`crates/`, `Cargo.toml`, or `Cargo.lock`. The common-test commit adds tests and
their `cfg(test)` declaration; it does not contain the separate single-read
production optimization.

The three build manifests retain source hashes, compiler commands, Rust
version, actual Cargo features/profiles, and executable hashes. Their named
server, Native, unit-test, and wire binaries matched those hashes during the
read-only archive review. The parent service uses the bounded O3, LTO-off,
debug-0, CGU-128 profile with the complete default service feature union.

## Local unit tests

| Archived log | Executed source | Passed |
| --- | --- | ---: |
| `build/parent-full-v1/pretest-0.log` — sorted set | Initial candidate test ELF, `b49ee6a` | 8 |
| `build/parent-full-v1/pretest-1.log` — list | Same initial candidate test ELF | 9 |
| `build/skip-common-tests-v1/test-0.log` — list | Common-test ELF, local `26900eb` | 12 |

These are **29 successful test executions covering 20 distinct test names**:
the later list run repeats nine tests and adds three single-read oracles.
They are filtered core runs, not a claim that the whole workspace was run
locally. Both unit-test builds use all features, O0 and enabled debug assertions.
The panic printed by the journal-unwind test is caught by that test; its final
status and each group result are successful.

The independently compiled, std-only wire driver in the common-test manifest
uses O3, LTO off, debug 0 and CGU 128. Its profile is determined by the recorded
`wire_driver.command`, not by the O0 test profile of its carrier manifest.

## Parent-only preflights

| Evidence | Actual coverage |
| --- | --- |
| `evidence/preflight-parent-v1/native.jsonl` | 39 successful Native fixture cells: 11 pop, 24 list and 4 controls; all final states verified |
| Same directory, `memory/write/sync.jsonl` | Python RESP2/3 correctness traces: 573 + 658 + 658 = **1,889 request/reply observations**, not 1,889 independent tests |
| `evidence/preflight-wire-v1/` | 14 Rust TCP representative cells: 10 Memory, 2 Write and 2 Sync; exact response bytes and final states verified |

All these cells use the **parent** Native core or service ELF from `3207c15`.
Compiling the wire client alongside the common-test build does not make the
server a candidate build. The 39 Native cells use 1 ms, batch 1 and warmup 1;
their records declare nice 19 and CPU 8. The Rust TCP cells use 1 ms and batch
1, with server CPU 7 and client CPU 8. Their 1–53 measured batches all carry
`p99_resolution_limited=true`. These timing observations are explicitly
**performance-ineligible** and are neither A/A nor candidate/parent pairs.

**Preserved metadata inconsistency:** all 39 Native `case.batch` descriptors
still say `16`, while the actual `command` and `raw.batch_cycles` say `1`.
The command and raw result describe what ran; the original descriptors were
not rewritten during archiving.

The Write/Sync correctness traces and all four durable Rust TCP cells verify
ACK-then-SIGKILL/native-reopen state. This is process-crash recovery evidence,
not a power-loss experiment. TCP records do not claim physical ring-wrap or
raw native-byte verification; the Native fixtures supply the layout checks.

## CI snapshot

`evidence/ci-aae18d9.json` records
[run 48754630302](https://github.com/nazozero/nazo-state/actions/runs/48754630302)
at **`aae18d9`**:

- `correctness`: successful source/dependency checks, fmt, clippy, core feature
  combinations, workspace all-features, reduced-capability checks and acceptance
  tools.
- `release-correctness`: successful ThinLTO release build and Linux admission,
  WAL, Write, directory-sync and bounded durable-batch fault checks. This is a
  different build profile from the local bounded performance profile.
- `optimized-correctness` and `native-service`: **skipped**. This snapshot does
  not establish optimized-workspace or macOS/Windows execution.

The snapshot predates the three common single-read oracle tests; their local
12/12 log is archived separately. Its 25 `new_test_lines` represent nine unique
test names repeated across feature configurations, not 25 distinct new tests.

## Archive boundary

The archive preserves 61 original files: the CI snapshot, both complete
preflight file sets, three build manifests and three unit-test logs. It omits
ELFs, dependency archives and full Cargo build JSON streams. Driver/tool
sources are maintained under `tools/research/pr158_session_b`; their measured
source and binary hashes remain in the receipts. Formal paired performance
results may be added separately later; these preflights retain their original
ineligible status.
