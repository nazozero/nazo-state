# Read guard ownership: adopt a limited independent increment

Integrated into #158 as `a5f8038553784ae8402971987a9822de40fb2562`, parent
`3484d69a`. Only tracking.rs, three ownership tests and the source manifest
change. Production src/crates/Cargo.lock/Cargo.toml exactly match measured
source/controller `16899d982fa335e58a92044f9fd979abae4b8ff7`.

## Mechanism and correctness

The inactive Read eligibility, finish and drop branches are inline. Existing
active work is outlined. ManuallyDrop owns the same Reading representation;
every active completion or cancellation replaces the field with None before
callbacks. Pending, Staged, Lua budget and key owners remain released on
normal, cancellation and unwind exits. No new state, allocation, clock,
synchronization, storage path or deferred work is introduced.

Three ownership tests were first run against the unchanged parent. The initial
Staged fixture failed because it omitted atomic(); that fixture correction is
retained in read-guard-local-control.json. Corrected parent tests passed3/3;
candidate default tracking26/26 and minimal25/25. Local Clippy's mismatched
rustc/clippy failure is retained; matched source CI49099694549 and controller
CI49101156775 both passed16 jobs/2 conditional skips, including workspace
Clippy and feature isolation. Initial workflow49099693341 failed before jobs;
its workflow-only correction is recorded, not silently converted to success.

Producer and measurement49101156789 completed. All four actual ELF byte
streams, SHA256, GNU BuildIDs and O3/ThinLTO/CGU1/debug1 compiler commands are
verified. Native is exactly parent3fd7e658; no Native retiming. Server3ed3ec68
and Commands176d8cd3 are new. Read's three old out-of-line entry points are
absent; active helpers have sizes6180/1781/173 B. TCP execute_with_reply grows
1324→1680 B and its stack reservation504→520 B; the unchanged18,475 B TCP
step reserves1448 B. Code generation is diagnostic, not a causal speed claim.

## Complete fixed panel

276 TCP and144 Commands windows, six balanced rounds, zero steal. All reply
and final-state checks passed. Reports summary.json/paired.csv/SUMMARY.md
replay byte-for-byte; an independent check reproduced all352 metric cells,
work counts, roles, quantiles and actual-product identity. No windows removed.
Parent/self invoke the same parent path. Actual tracking controls enable ON
and verify TRACKINGINFO on every measured connection before warmup; these
are separate from the older OPTIN control connection.

Paired percentage medians relative to the accepted combination:

| Surface | QPS | CPU/op | P99 | P99.9 |
|---|---:|---:|---:|---:|
| TCP16/P16 GET | +1.580 | -1.236 | -1.140 | +0.181 |
| TCP16/P16 SET | -0.372 | -0.134 | -0.330 | +10.641 |
| TCP16/P16 MGET | +1.477 | -1.678 | -1.007 | +0.635 |
| TCP16/P16 mix | +1.437 | -1.601 | -1.356 | +0.924 |
| TCP4/P1 GET | +3.057 | -2.410 | -4.225 | -10.374 |
| TCP16/P64 4KiB GET | -0.588 | +0.544 | +0.146 | -6.347 |
| TCP after tracking OFF | +1.279 | -0.878 | -1.288 | -2.937 |
| TCP separate OPTIN control | +1.142 | -1.154 | -1.544 | -1.346 |
| TCP every caller ON GET | +0.707 | -0.840 | -1.151 | -1.756 |
| TCP every caller ON MGET | +0.344 | -0.326 | -1.258 | -6.405 |
| Commands4 GET | +1.291 | -1.691 | 0.000 | +10.136 |
| Commands4 SET | +5.741 | -4.762 | -1.741 | -3.281 |
| Commands4 MGET | +2.082 | -2.260 | -1.099 | -1.618 |
| Commands4 mix | +2.777 | -3.140 | -1.167 | -46.874 |
| Commands1 GET | +3.271 | -3.228 | -1.458 | -7.517 |
| Commands1 SET | +10.584 | -9.552 | -2.215 | -12.815 |

TCP GET/MGET CPU improve6/6; mix5/6. Commands CPU improve34/36 pairs.
Actual tracking GET/MGET gains approach their AA offsets: claim no material
active-path improvement. No comparison versus main is invented for tracking.

## Adverse evidence and limits

- TCP SET QPS worsens5/6, median-0.372% versus AA0.371%. Its P99.9 worsens4/6,
  +10.641%/+35,688.5 ns versus AA0.143%. This tail result remains adverse;
  failing the predeclared five-sign review rule does not erase it. P99 improves
  in4/6 and CPU is mixed3/6. No tail nonregression claim.
- 4KiB GET QPS/CPU/P99 are slightly worse with3/6 adverse signs each. Anonymous
  PSS rises38 KiB (5/6), total54.5 KiB; no heap-state change is asserted from
  total PSS alone.
- TCP GET total PSS+206 KiB (4/6); mix+120.5 KiB (4/6). Actual tracking MGET
  total PSS+157.5 KiB (6/6), anonymous+2 KiB. Commands MGET+121 KiB (4/6),
  mix+177.5 KiB (5/6), anonymous0/+4 KiB. All increases remain in raw evidence.
- Commands4 GET P99.9+10.136% (3/6) with AA-19.840%; SET AA+52.612%.
  Commands mix's -46.874% tail is also not a robust general gain. TCP
  after-tracking AA P99.9+11.906%. Never subtract AA or claim a blanket gate.
- Six rounds support an engineering adoption judgment, not a confidence or
  universal Pareto claim. This is Memory timing; Write/Sync correctness comes
  from CI, not an invented persistence throughput result.

The modest ordinary-TCP and clearer Commands benefit justify the small,
ownership-preserving change with these explicit limits. It adds neither a
new execution mode nor a cost moved outside the measured operation.

## Overall acceptance remains failed

On this host candidate/main ordinary TCP GET/SET/MGET/mix QPS are
-34.89/-39.40/-31.42/-36.06%; CPU +53.23/+64.91/+46.82/+56.10%.
These are this host's paired ratios, not combined with older hosts or leaf
percentages. The previous Native variable-write failure remains until H's
independent successor is fully reviewed. No main merge, release or final
acceptance is authorized by this decision.

## Evidence

read-guard-evidence/ retains both complete small measurement ZIPs, independent
review and integration receipts, CI/job/artifact metadata, actual-product
receipt, compressed build manifest and active-helper disassembly. Product
artifact16671562070 ZIP40de5a40 is391,145,659 B; TCP16672185088 ZIPb0978812;
Commands16671077885 ZIP7ef54703. Full hashes are in the receipts.

Combined-source line reports in combined-evidence/profile-lines.zip are an
offline decode of already collected data, run49101156793. They identify lock
and atomic source lines, not contention, cache misses or removable fractions.
The dependency audit found identical parking_lot versions/default features;
Native links the server build's existing rlibs. No new traffic was run for
these checks.
