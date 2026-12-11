# Independent demand metrics reader

The prospective input is exact-ELF reuse run `48854468538`, tool head
`2738c1de0b52c206a9b7ccc928464f9f62fbaa47`. Its measured seven Rust driver
sources and four executable bodies remain from original
`7e98d1d499cf23cafb4a4dce5ac444403b744f27`, not the lint-maintenance tree.
This reader is ordinary Python stdlib code and imports none of the producer
runner, analyzer or its fixtures. The compact protocol and driver hashes were
extracted with native Git. No new run result was read before this reader froze.

The actual original first-cell body and partial row are retained only as a
regression fixture. They demonstrate a successful PING ACK followed by the old
reader's eight-versus-seven-settings bug. A separately marked prospective copy
may validate numerically; the historical row remains partial. This does not
add an accepted measurement to either original or new study. The corrected
study's 108 contract-only SMOKE cells and all `origin/` data are excluded from
performance calculations. Only top-level `demand-aa` and `demand-ab` are read.

The reader independently reconstructs the fixed C18/S24/I12 cases, 1,728-cell
order per panel, per-phase command ledgers, exact integer histograms, process
CPU deltas and cumulative waited-child CPU. It recomputes every AA primary
ratio and both execution-order strata. A complete AA failing its prospective
gate is inconclusive if no AB was started. A partial observation is incomplete,
not a fabricated full-panel gate failure. AB requires the same invocation's
complete AA reconstruction.

Cold uses actual constructor-to-business ACK; TCP starts at the controller's
server spawn. Model preparation precedes the Embedded constructor marker but
remains in the whole lifecycle. No cold-event tail quantile is estimated. Cold
memory observations must be explicitly deferred until after business ACK.

Activation is one synchronous GET connection following a fixed schedule,
alongside the Lua lane. It is not an unlimited concurrent arrival generator.
Every successful cell must retain all 30,000 index/scheduled/send/ACK rows.
Windows follow index, even when ACKs spill. Scheduled and service latency,
lateness, drain, first/hot brackets and both half-open overlap definitions are
reconstructed. Collections below 10,000 samples do not establish P99.

CPU uses process clocks for inner spans and continuous controller getrusage for
the complete waited-child family. These are alternate ledgers. Embedded has one
unique measured PID; TCP has two. Their totals are never added to the outer
family total. Controller CPU is disclosed separately.
Normal durable reopen is included in the complete-cell interval and family
ledger. Its own retained terminal reply bytes, process-clock phases, normal
shutdown and memory snapshots are checked and reported. Missing reopen CPU,
an outer interval ending before recovery, or a forced shutdown rejects a cell.

Input JSON rejects duplicate/nonfinite values. JSONL is processed one row at a
time; only one raw report and its histograms/arrivals are resident. A report-size
guard is 64 MiB, never a truncation. The frozen pulse has 30,000 fixed-width rows;
the sole large steady histogram is a serial nonnegative-latency histogram under
the 180-second cell limit. Distinct positive integer latencies have a minimum
triangular sum, bounding its bin count to about 600,000 at that extreme. This
supports a conservative 64 MiB guard for this fixed driver. A guard violation
is an audit limitation requiring retained evidence, never a valid zero or a
replacement sample.

Outputs are a compact receipt, cell/phase/kind/window/overlap/paired CSV files and
case summaries. Full raw histograms and arrivals remain in the input artifact;
they are not duplicated into matrix-wide Python lists or output JSON. Expected
derived output is on the order of tens of MiB for a complete two-panel study;
this is a design estimate, not an observed artifact size. Every adverse pair,
both order strata and six block medians are retained. Zero-denominator ratios
are non-computable, never one; they cannot pass an AA quality gate. Empty or
sub-floor overlap subsets retain count/min/max but have no claimed P99.

Source/ELF/runtime/actual-command reconstruction is performed by the sibling
independent source reader. This metrics reader still binds panel identities,
frozen driver hashes, data references, protocol and two correctness receipts.
The source receipt is linked by manifest/protocol/source hashes; a source-reader
failure must not suppress numerical diagnostics. Acceptance requires both
independent results. Neither reader reruns semantic tests or treats an unrecorded
per-request wire reply as if it were present: only retained terminal reply bytes
and source-backed verification/histogram records exist for all requests.

The CLI is `audit_demand_metrics.py --evidence PATH --repository GIT
--output NEW_DIRECTORY --provenance VERIFIED_DOWNLOAD_JSON`. The required
provenance binds the actual new ZIP metadata to run/head; neither the unknown
artifact ID nor its future hash was invented in the reader. Same-job original
compiled-input receipt and sidecar references are bound, but full ELF/rlib
content, original compiler/public-test logs and full SMOKE source/command proof
remain the sibling source reader's scope. Numeric diagnostics continue after
source metadata failure; acceptance cannot.

Receipt `status=verified` means complete numeric validation for either
`observed_outcome=complete-AA-AB` or `AA-quality-inconclusive`. These differ from
source-audit verification and from passing the AA admission gate. A partial
prefix exits unsuccessfully with diagnostic CSVs and no fabricated complete
quality verdict. A complete AA failure is an inconclusive product comparison,
not a candidate win/loss. No outcome automatically adopts the product change.
