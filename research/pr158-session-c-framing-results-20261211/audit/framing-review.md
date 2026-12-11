# Session C: independent framing TCP artifact review

Original run: `48791883188`, source study `a8e41ae905b75113876976094acdb09fd9d3d646`.
Frozen product pair: `3207c15d75d926846fde6d3e368d4de81a4dca3d` → `63b30d939eba0785aacdc25cd98dbc58a2dced35`.

## Result

The archive is internally consistent. The workflow is diagnostic because one same-ELF A/A client-CPU median is outside the frozen bounds; it is not a demonstrated product-correctness failure. The independent first pass completed 873,174 checks with no integrity mismatch. The separate source/Cargo linkage pass completed 12,946 checks with no mismatch. Neither analyzer required a repair after execution.

All 504 measured rows and 12 functional-only smoke rows are present. All measured clients reached 3 seconds and at least 1,000 batches; actual minima were 3.000000249 seconds and 10,039 batches. The 12 one-batch smokes are functional evidence only; they are not claimed to have reached a measured duration. The measured Write/Sync controls have 48 actual SIGKILL/open receipts, 24 in A/A and 24 in A/B. They time MGET reads after setup, not sustained synchronous writes.

Both exact service identities passed 101 network cases, 45 tracking cases and 36 new normal framing cases. Independent offline replay parses each new fixture's original attempted requests and received responses, applies SET/DEL/GET/MGET to a separate map and verifies all replies including array order/null/empty values. Per product this checks 786 commands and 276 exchanges, across Memory/Write/Sync and RESP2/RESP3. Existing benchmark final-state/reopen flags are linked to the retained raw driver outputs; the report does not invent absent per-request benchmark transcripts.

## All 21 A/B cases

Each ratio is the median of six paired candidate/baseline ratios. T above 1 is higher throughput; CPU and P99 below 1 are lower cost. Direction is the number of individually improved pairs for T / server CPU / P99, each out of six. P99 is full closed-loop batch latency, including response checks; P16 is not per-command latency.

| Case | T | Server CPU/op | P99 | Total CPU/op | Improved pairs T / CPU / P99 | Same-ELF A/A |
|---|---:|---:|---:|---:|---|---|
| mget-n1-wire32768-resp2 | 1.061054 | 0.961269 | 0.945309 | 0.960282 | 3 / 4 / 3 | pass |
| mget-n4-wire32768-resp2 | 0.963577 | 1.018387 | 1.016950 | 1.028632 | 2 / 1 / 2 | fail |
| mget-n8-wire32768-resp2 | 1.017830 | 0.984613 | 0.989352 | 0.987970 | 5 / 5 / 6 | pass |
| mget-n16-wire32768-resp2 | 1.019099 | 0.985504 | 0.984676 | 0.986746 | 6 / 6 / 5 | pass |
| mget-n340-value128-resp2 | 1.084196 | 0.914865 | 0.933673 | 0.930146 | 6 / 6 / 6 | pass |
| mget-n341-value128-resp2 | 1.088548 | 0.912153 | 0.935730 | 0.924011 | 6 / 6 / 6 | pass |
| mget-n342-value128-resp2 | 1.028532 | 0.883932 | 0.933274 | 0.895994 | 6 / 6 / 6 | pass |
| mget-n511-value128-resp2 | 0.961395 | 0.967653 | 1.012770 | 0.997368 | 0 / 6 / 0 | pass |
| mget-n512-value128-resp2 | 0.997060 | 1.002937 | 1.079486 | 1.037462 | 2 / 2 / 0 | pass |
| mget-n8-wire65536-resp3 | 1.028037 | 0.993510 | 0.987641 | 0.987547 | 6 / 5 / 4 | pass |
| mget-n512-value128-resp3 | 0.998647 | 1.001532 | 1.029497 | 1.033891 | 2 / 2 / 1 | pass |
| mget-n8-p16-wire32768 | 1.000666 | 0.999083 | 0.982779 | 0.999560 | 3 / 3 / 4 | pass |
| tcp4-mget-n8-wire32768 | 1.006240 | 0.994265 | 0.994443 | 0.996831 | 5 / 5 / 3 | pass |
| tcp4-mget-n16-wire32768 | 1.016951 | 0.982554 | 0.988944 | 0.984871 | 6 / 6 / 6 | pass |
| mget-n8-below-entry-32764 | 0.998141 | 1.008680 | 1.005763 | 1.002685 | 3 / 2 / 2 | pass |
| get-p1-resp2 | 1.008187 | 0.992932 | 0.990382 | 0.994473 | 6 / 6 / 4 | pass |
| get-p16-resp2 | 0.998338 | 0.996450 | 1.013415 | 0.998319 | 3 / 4 / 2 | pass |
| set-p16-resp2 | 1.013391 | 0.989817 | 0.996789 | 0.992718 | 5 / 5 / 4 | pass |
| mixed50-p16-resp3 | 1.008399 | 0.997170 | 0.992637 | 0.996405 | 6 / 4 / 4 | pass |
| write-mget-n8-wire32768 | 0.998808 | 1.002072 | 1.002319 | 1.001373 | 3 / 2 / 2 | pass |
| sync-mget-n8-wire32768 | 1.001038 | 1.002868 | 1.004637 | 1.002684 | 4 / 3 / 2 | pass |

The single failed A/A median is `mget-n4-wire32768-resp2` client CPU/op = **0.9301330900599052**, outside inclusive [0.95, 1.05]. The other 104 of 105 A/A metric medians pass. Its A/B values remain visible and diagnostic; no samples are dropped and no ratio is corrected by A/A drift.

## Adoption evidence and counterexamples

- n340 and n341 have consistent local improvements: throughput +8.42%/+8.85%, server CPU/op −8.51%/−8.78%, P99 −6.63%/−6.43%, all six pairs in each direction. n342 also improves all six pairs for those metrics (T +2.85%, CPU −11.61%, P99 −6.67%).
- **n511 contradicts unconditional adoption:** throughput ratio 0.961395 (all six lower) and P99 1.012770 (all six higher), despite server CPU ratio 0.967653. Its total CPU ratio 0.997368 is approximately flat. This control's A/A medians pass, so the regression is not dismissed using the n4 A/A failure.
- n512 RESP2 has P99 1.079486 and total CPU 1.037462; RESP3 has P99 1.029497 and total CPU 1.033891. Their throughput is approximately flat and the wider-tail/client-cost effects remain adverse evidence. Recorded client CPU/op is 1.157604 for n511 RESP2, 1.218044 for n512 RESP2 and 1.203707 for n512 RESP3. This is a measured +15.76%/+21.80%/+20.37% client cost, not a claim that a specific syscall mechanism caused it.
- n1 has T median 1.061054 but only three of six throughput pairs improve; it is not evidence that descriptor reduction alone explains the observed outcome, because the all-Some n1 descriptor count does not decrease.
- Small ordinary controls are mixed. RESP2 GET/P16 has T0.998338/P991.013415, below-threshold MGET T0.998141/CPU1.008680/P991.005763, Write read T0.998808/CPU1.002072/P991.002319 and Sync read CPU1.002868/P991.004637. These values do not support a universal throughput/CPU/P99 improvement claim. SET/P16 and MIX50/P16 have local modest positive medians; all raw direction counts are retained above.
- No inference is made that P16 always bypasses direct sends or that a particular case hit a specific syscall count; the artifact contains no per-call send instrumentation. The n511 result refutes using the previous allocation/iovec mechanism observation as sufficient end-to-end acceptance.
- Endpoint memory observations have both signs. Paired server PSS deltas have medians +188 KiB for n1, +43 KiB for n340, −70 KiB for n511 RESP2, +3 KiB for n512 RESP2, and −79 KiB for n512 RESP3. Write-read is −381.5 KiB while Sync-read is +25.5 KiB. These are complete process endpoint samples and do not isolate the framing directories or prove a general memory reduction.

## Source, build and measurement boundary

Each arm has 2,416 tracked source records unchanged before/after the build and 513 builder input hashes linked to those records. The only cross-arm tracked differences are `crates/nazo-state-server/src/lib.rs` and `docs/convergence/source-manifest.json`. Both build at the same absolute source path. The original Cargo JSON contains the actual fresh=false core library, server library and service executable records.

- Actual core features: fixed-clock, json, key-watch, persistence, probabilistic, search, timeseries, vector.
- Actual server features: default, probabilistic, sentinel, timeseries, vector.
- Actual Cargo artifact profile: opt_level=3, debuginfo=0, debug_assertions=false, overflow_checks=false, test=false.
- LTO=off and codegen-units=128 are the retained execution environment overrides and frozen builder contract. The Cargo command was not verbose; neither build log contains the full rustc invocation or `lto=`/`codegen-units=` arguments. This review does **not** claim a separate verbose-rustc verification.
- The workflow excludes service and dependency ELF bodies. Server SHA identities are linked across build/freeze/config/panels/correctness receipts, and all measured rows use one recorded wire ELF. These are same-run identity checks, not an independent rehash of unavailable ELF bytes.
- The measured source is frozen 3207 plus independent framing, not the latest integrated #158 source. This is full functionality at that frozen source and O3/off/128 declared profile, not final default ThinLTO release-performance acceptance.
- One server logical CPU and one client logical CPU are on two observed distinct physical sibling groups. TCP4 shares the client CPU. Thread snapshots remain outside the original timing boundaries; none showed named multi-reactor workers. CPU values retain the original serial sampling skew; endpoint RSS/PSS are not peaks or causal attribution.

## Files

`framing_independent_recheck.py` is the first-run performance/wire/CPU analyzer. `framing_source_recheck.py` is its separate source/Cargo identity supplement. `framing-independent-v1.json` and `framing-source-independent-v1.json` contain all checks, rows, memory observations and paired values. `framing-audit-v1-identity.json` preserves the original script and archive hashes. No benchmark or product execution was repeated.
