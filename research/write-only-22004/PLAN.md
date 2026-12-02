# 22004: Write-only selection, fixed before measurement

Base 1be418ac11b1df90e8291968b74f0a56ea16e70f. Inherit C 4ecec344,
U 61b7065d, V 01aa13cd. No transfer of all-mode performance qualification.
Only ordinary Write append gathers header/payload; Sync append and checkpoint
use sequential writes via one const-generic frame encoder. No other runtime change.

Use unchanged examples/reliability_probe.rs, Rust 1.100.0, root locked deps,
release thin LTO / codegen-units=1 / debug=1, default secure hash and allocator.
Same newly built pair of ELF files on all hosts. No preload/tracing during timing.
Six balanced AB/BA pairs, shared per-round workload seed, no exclusions:

- B: Write overwrite 64/4096 bytes x 1/4 callers; 131072 operations;
  separate throughput and latency passes (96 processes). Final barrier inside work.
- B and C: original adverse mixed20 (20% writes), 4 callers, 4096 bytes,
  4 cycles x 4096 operations, each cycle barrier + checkpoint (24 processes).
- A: Sync 64B/1, 4096 operations, throughput and latency (24 processes).
- B: Memory mixed20, 4 callers, 64/4096 bytes, 1048576 operations (24 processes).
- B: Write allocation controls, 4 overwrite cells, 4096 ops, two pairs (16 processes).

Total 184 measurement processes. Initialization, final value copy, drop, recovery
and verification are included in new wait4 whole-process CPU/wall/peak-RSS receipts;
original probe work-window metrics and endpoint RSS/PSS remain separate. Disk
logical/allocated bytes, observed pre-checkpoint WAL size, checkpoint total/max,
barrier and reopen wall time retained. No full-lifetime peak PSS qualification.
No per-request tail inference from a maintenance aggregate or untimed process.
Sync P99.9 remains unqualified (<100000 samples). No long-term/power-loss claim.

Source/ELF and separate real strace controls must prove both selection branches
and checkpoint file writes. Reuse exhaustive partial/error frame tests, add
selection/byte-equality test. Run existing Write fault controls and required CI;
inherit V real cross-iovec checkpoint control as historical all-mode evidence,
not evidence that the new checkpoint uses writev.

Gates unchanged from acceptance/criteria.json: throughput paired median >=0.95,
CPU/RSS/PSS <=1.05, qualified tails <=1.10 for non-regression. Report absolute
medians separately from median of per-round ratios. Keep every adverse row and
all historical counterexamples, especially C maintenance CPU 1.293 and Sync P99
1.120. Selection alone is not a causal explanation of either. If Write benefit
or necessary maintenance/non-regression gates fail, retain production and end
the direction; no search for favorable samples or expanded performance matrix.
