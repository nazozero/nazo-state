# Session E: closed ordinary capability study, independently audited

## Disposition

The study is **closed at the original union A/A validity failure**. The reduced comparison completed its own valid A/A panel and all 48 A/B windows. The subsequent union A/A panel failed; **zero union A/B windows ran**. There are **144 observed windows and 18 paired case summaries**, from a preregistered 192-window schedule. This is not a complete successful four-panel study and it must not be retried or completed by resuming the output.

The completed reduced comparison shows a substantial reduction in measured resident process PSS in this ordinary workload. It does **not** establish a throughput improvement, performance equivalence, or a Pareto improvement. Native GET is slower with higher CPU and P99 in all four pairs. TCP mixed P99 is higher in all four pairs. The unexecuted union A/B comparison has no runtime performance result.

Primary records: [workflow run 48793310835](https://github.com/nazozero/nazo-state/actions/runs/48793310835), [artifact metadata 16527918480](https://api.github.com/repos/nazozero/nazo-state/actions/artifacts/16527918480), the complete [GitHub metadata and raw job log receipts](metadata/receipts.json), and the independently recalculated [original-ZIP audit](validation/original-zip-audit.json). Every original non-ELF member is preserved byte for byte in `members.tar.xz`; [manifest.json](manifest.json) maps all 519 original members, including the nine explicitly excluded ELF bodies.

## Exact experiment identity

- Research head: `6e7bd0a532184a21f5c3e124ebc6210091c7aa74`.
- One frozen product commit: `ef94acbc0f3a0d877c6518db33ef724d8eb6852d`.
- Product tree: `adcdbbdbd9aa36ae2e1d33cf00f6e5be37bd0410`.
- Workflow attempt: 1; job: `150011790443`; final GitHub conclusion: failure.
- The run finished at `2026-12-11T14:02:13Z`. Its explicit failure classification is `AA_validity_rejected`, with `automatic_retry: false`.
- Rust/Cargo 1.100.0, explicit target `x86_64-unknown-linux-gnu`, release O3, LTO off, debug info off, 128 codegen units, two build jobs, incremental compilation off, debug assertions off, overflow checks off.

All three capability closures used the same absolute product source path. Before/after tracked-file maps were identical and clean for every build. Actual target Cargo artifacts and verbose compiler commands were checked, including exact feature cfgs, profile, LTO and codegen units. The union core artifact was legitimately fresh: it reused the full core artifact with identical filenames, profile, features and retained rlib SHA; its original full-build compiler command is preserved. The server library and binary compiled separately for each closure. Each driver was linked to the corresponding frozen dependency receipts.

| Flavor | Core features | Service features |
| --- | --- | --- |
| full | fixed-clock, json, key-watch, persistence, probabilistic, search, timeseries, vector | default, json, probabilistic, search, sentinel, timeseries, vector |
| reduced | fixed-clock, key-watch, persistence, probabilistic, timeseries, vector | probabilistic, sentinel, timeseries, vector |
| union | same eight core features as full | same four service features as reduced |

The fixed common workload uses 4,096 keys, 32-byte key-specific binary values, Memory storage, one client and no pipelining. Native uses 16 shards, Embedded 16, TCP 32. GET traverses all 4,096 keys per cycle. Mixed traverses two changed SET/GET phases, using versions 1 then 0: 16,384 measured commands per cycle. Eight complete warmup cycles, every measured reply and all post-run keys are checked. Native and service consume identical RESP plan bytes; Native decoding is outside timing. Both archived plans are byte-identical to the earlier reviewed plan-only preparation. Latency covers one query and reply-byte validation, including owned Native GET destruction, but excludes histogram insertion. Throughput includes histogram updates and loop checks. Process CPU covers ready-to-measured counters, including bounded report and barrier overhead.

This measures ordinary operations shared by the closures. It contains no JSON/Search command or object and cannot establish a full-functionality speedup from disabling those capabilities.

## Exact stage order and failure

| Stage | Windows | Start UTC | Finish UTC | Outcome |
| --- | ---: | --- | --- | --- |
| reduced-aa | 48 | 13:47:19.432416 | 13:52:12.790996 | All six original median gates passed |
| reduced-ab | 48 | 13:52:12.797649 | 13:57:05.729685 | Complete verified paired data |
| union-aa | 48 | 13:57:05.735735 | 14:01:58.869992 | Rejected by server CPU gate |
| union-ab | 0 | — | — | Never started |

The failing cell is `ordinary-tcp-mixed`. A/A uses two aliases of the **identical full binaries**, not a union-versus-full comparison. Its median second/first server CPU ratio is **0.9300898866116257**, outside the original inclusive 0.95–1.05 bound. The four server CPU ratios are 1.0598290598290598, 0.8957528957528957, 0.825, and 0.9644268774703557. Throughput and P99 gates passed in that cell; no other union A/A cell failed.

The same cell's combined server-plus-client CPU median is 0.9536149979622335. This lies inside 0.95–1.05, but the declared original gate uses the observed server process. It does not override or replace the failed server gate. The fixed fail-closed behavior correctly prevented all union A/B execution. No A/A bias was subtracted, pairs were not trimmed, and no experiment was rerun.

The later noise failure does not erase the earlier verified reduced A/B observations. It limits confidence in small timing differences and does not authorize extrapolation to the missing union comparison.

## Completed reduced A/B results

The following numbers are **medians of four paired reduced/full ratios**, not ratios of independently computed medians. Greater throughput is better; lower CPU, P99 and resident memory are better. Primary CPU/PSS mean the Native or Embedded process, or the TCP server. Total CPU/PSS add the separately measured TCP client, and equal primary values for Native/Embedded.

| Cell | Throughput | Primary CPU/op | Total CPU/op | P99 upper bound | Primary PSS | Total PSS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| native-get | 0.990926 | 1.009183 | 1.009183 | 1.018353 | 0.693842 | 0.693842 |
| embedded-get | 1.001980 | 0.998605 | 0.998605 | 0.997076 | 0.731351 | 0.731351 |
| tcp-get | 1.003870 | 0.990226 | 0.992806 | 0.976847 | 0.768674 | 0.732436 |
| native-mixed | 0.997530 | 1.003274 | 1.003274 | 1.006969 | 0.705340 | 0.705340 |
| embedded-mixed | 0.999729 | 0.999016 | 0.999016 | 1.030195 | 0.731288 | 0.731288 |
| tcp-mixed | 0.987154 | 1.035152 | 1.022376 | 1.046619 | 0.772615 | 0.734328 |

The throughput medians span 0.987154–1.003870. Native GET has a 0.990926 throughput ratio and 1.009183 CPU ratio; all four throughput ratios are below one and all four CPU/P99 ratios above one. TCP mixed has throughput 0.987154, server CPU 1.035152, combined CPU 1.022376 and P99 1.046619. Its P99 is higher in every pair. Embedded mixed P99 is 1.030195 despite approximately unchanged throughput.

TCP CPU ratios are variable even within the completed comparison: GET server CPU spans 0.879962–1.083700 and combined CPU 0.911635–1.061514. Mixed server CPU spans 0.924303–1.091200 and combined CPU 0.952494–1.066821. These observations do not support an equivalence claim or a small reliable CPU gain.

### Absolute resident PSS

Values below are exact median KiB across the four windows for each role. Pair-ratio medians above should not be reconstructed by dividing these absolute medians.

| Cell | Full primary KiB | Reduced primary KiB | Full total KiB | Reduced total KiB |
| --- | ---: | ---: | ---: | ---: |
| native-get | 16068.5 | 11140.0 | 16068.5 | 11140.0 |
| embedded-get | 22847.0 | 16723.0 | 22847.0 | 16723.0 |
| tcp-get | 10904.5 | 8382.0 | 26671.5 | 19515.5 |
| native-mixed | 25022.5 | 17654.5 | 25022.5 | 17654.5 |
| embedded-mixed | 31948.5 | 23358.0 | 31948.5 | 23358.0 |
| tcp-mixed | 10814.0 | 8399.5 | 35587.0 | 26203.0 |

Every cell has lower total PSS in all four reduced/full pairs. The total PSS median ratios range from 0.693842 to 0.734328. TCP server-only PSS ratios are 0.768674 for GET and 0.772615 for mixed; including the client gives 0.732436 and 0.734328 respectively. This distinguishes server cost from client cost instead of moving it out of the reported scope.

These are whole-process after-measurement resident snapshots. They include the fixture, retained plan/driver data, allocator state, code pages and runtime. They are not intrinsic byte-store object sizes or peak PSS. Summing RSS counts shared resident pages more than once. Before/after RSS/PSS, observed-process VmHWM, CPU snapshots and counter quantization are retained in the raw members and audit.

### Pair directions

Counts indicate only the direction of the four measured pairs, not a significance test.

| Cell | Higher throughput | Lower total CPU/op | Lower P99 | Lower total PSS |
| --- | ---: | ---: | ---: | ---: |
| native-get | 0/4 | 0/4 | 0/4 | 4/4 |
| embedded-get | 2/4 | 2/4 | 2/4 | 4/4 |
| tcp-get | 3/4 | 2/4 | 3/4 | 4/4 |
| native-mixed | 1/4 | 1/4 | 1/4 | 4/4 |
| embedded-mixed | 2/4 | 2/4 | 2/4 | 4/4 |
| tcp-mixed | 1/4 | 2/4 | 0/4 | 4/4 |

All 144 completed windows contain at least 159,744 verified operations. Every histogram count sums to its operation count, P99 was independently reconstructed from raw buckets, and every measured duration is at least five seconds. Timing ends at a complete workload cycle, so actual elapsed time can exceed five seconds; throughput uses actual elapsed time. The sample count exceeds 10,000, but correlated sequential operations and four pairs do not imply a confidence guarantee.

## ELF sizes and natural control

These are actual unstripped executable file bytes under the declared O3/no-LTO profile. They are not resident memory and are not a claim about the default ThinLTO production profile. All nine archived bodies were streamed and SHA-verified during the original ZIP audit without extracting or executing them.

| Image | Full bytes | Reduced bytes | Union bytes | Reduced/full | Union/full |
| --- | ---: | ---: | ---: | ---: | ---: |
| server | 79,567,144 | 44,646,096 | 49,772,512 | 0.561112 | 0.625541 |
| native | 11,829,944 | 5,467,640 | 11,829,944 | 0.462186 | 1.000000 |
| service | 70,073,600 | 40,664,672 | 45,475,592 | 0.580314 | 0.648969 |

Full and union Native bodies are byte-identical: SHA-256 `48d243fcec733fbbf6505c40c6605e5ca2c16e4ad5e1129acef1de688e0e480e`, 11,829,944 bytes. Their retained core rlib receipts are also identical: SHA-256 `938080392395b26d87e5a4b1fe56f90fdde167ade9bedefcb9b7317469710836`, 39,002,962 bytes. The rlib bodies were not in the original artifact and are not claimed to have been independently rehashed.

The union build therefore preserves the full core closure while trimming the service closure; its static ELF size result is real. This study supplies no union runtime A/B result because the preceding identical-full A/A failed.

## Prior failure, provenance and limits

The previous [run 48790843961](https://github.com/nazozero/nazo-state/actions/runs/48790843961) produced zero measurement samples and failed when the new research Native driver imported `Native` from the crate root. Comparing the two artifact harnesses finds exactly one changed member and one import-line correction: `nazo_state::{ByteStore, Native}` became `nazo_state::{ByteStore, native::Native}`. The exact [diff is preserved](validation/harness-import-fix.diff). Product commit, plans, intervals, pair counts, cases and gates did not change.

The independent offline auditor initially failed to recognize ANSI SGR-colored `Running` lines in Cargo stderr. Its [formatting diagnostic is preserved](validation/auditor-parser-sgr-diagnostic.json). Stripping SGR codes only in the command-parsing view resolved that analysis issue; original log bytes were unchanged. This was not a build failure, product failure, study continuation, or experiment retry.

The completed workload is Memory-only and sequential. It does not test saturation, high concurrency, remote-machine networking, JSON/Search object workloads, persistence/restart behavior, or latest-main integration. Those require their own separately attributable evidence. Full and reduced do not expose the same enabled capability set; only this ordinary command subset is common. No automatic winner or adoption decision is made here.

## What this package preserves

- `members.tar.xz`: all **510 original non-ELF members**, **29,570,114 bytes** before compression, preserved exactly, including raw stdout/stderr, histograms, process snapshots, schedules, plans, source maps, Cargo records, driver source and build/link receipts.
- `manifest.json`: all **519 original member hashes and byte counts**, with nine explicit ELF-body exclusions; original artifact/run/job identities, original ZIP SHA/size, and the new TAR/XZ container identity.
- `metadata/`: full run, artifact and jobs payloads plus the raw decoded GitHub job log and their byte receipts.
- `validation/original-zip-audit.json`: the complete original-ZIP independent audit, including all 144 raw recomputations, 18 case summaries, actual compiler evidence and all nine streamed ELF hashes.
- `review/audit_zip_original.py`: exact source of that original audit. `review/audit_ordinary.py` changes only the archive body's availability hook and binary-scope wording; the [small diff](review/adapter-changes.diff) is preserved. The compiler-command, flag, histogram and paired-statistic function ASTs remain identical.
- `review/verify.py`: portable standard-library verifier and recalculator. No old absolute workspace is accessed, no study harness is imported, and no product is compiled, loaded or executed.

**Not included:** the nine ELF bodies and the original ZIP container bytes. Retaining their SHA/size metadata is not equivalent to retaining those bodies. The compact package can independently rehash all 510 preserved members and recalculate all numeric observations; it cannot rehash absent ELF bodies. The earlier original-ZIP audit performed that streaming verification and is explicitly a retained prior observation.

The original ZIP is artifact `16527918480`, 78,117,095 bytes, SHA-256 `2ea2831e44d385f23bd1f8ab533f8f1a4364328d66c55db181f97e7b1decc0d1`. Its API expiration is `2027-01-10T14:02:00Z`; the local original remains preserved pending publication confirmation. The new archive is a different container, not an identical original ZIP.

## Offline replay

From any directory with Python 3.11 or newer:

```sh
python3 /path/to/package/review/verify.py --output /path/to/new-verification.json
```

The verifier requires exactly 510 preserved bodies, links all 519 original member hashes, recalculates all 144 observations and 18 case summaries, rechecks feature/profile/source identity, confirms the original gate failure and absence of union A/B, and reports that zero absent ELF bodies were rehashed. It performs no product execution. The package's completed replay receipt is retained at `validation/portable-verification.json`.
