# Round 1: fewer cleanup reads did not establish a general speedup

**Disposition:** the coverage candidate has not established a substantial
original contribution or a general performance improvement. Do not integrate it
into the baseline engine. One narrow apparent win needs stronger controls before
even a component-level conclusion.

## Reproducible evidence

- Executed source: `a3263478b8bbd093a6e593ce64d702f080c7c446`.
- Rust 1.100.0, release/thin LTO, no added target-native flags.
- Visible VM CPU: Intel Xeon Platinum 8573C; benchmark pinned to allowed CPU 2.
  No physical-core exclusivity or hidden-host-load guarantee is inferred.
- 9 variants × 11 scenarios × 3 sizes × 9 repetitions = **2,673 timed rows**.
- Sizes: 1,024, 65,536 and 1,048,576 fixed slots. One full warmup per variant;
  all nine order positions balanced within each case. Same seed/trace per variant.
- Exact collection-set and final-state validation passed before every case's
  timings. Timed output/digests and mandatory final drainage also passed.
- All timing repetitions retained. Small-case dispersion is material; inspect
  ranges/MAD in the generated report. This is not a production latency study.

Files: [environment and commands](results/round1/environment.json),
[per-run timings](results/round1/timings.csv),
[deterministic work and inputs](results/round1/work.csv),
[complete recomputed report](results/round1/summary.md).
The runner retains aggregates, seeds and source/binary hashes; no large trace,
payload corpus, executable or build output is committed.

## Main comparisons

These are active-phase median milliseconds, including all updates and requested
cleanup. Different rows are different traces, so compare variants within a row.
The full report separately accounts for setup and final drain.

| Slots | Scenario | Fastest measured control | Control ms | Coverage ms | Coverage / control |
|---:|---|---|---:|---:|---:|
| 65,536 | Dense renewal | scan | 3.490 | 7.406 | 2.122 |
| 65,536 | Mixed changes | scan | 6.928 | 14.316 | 2.066 |
| 65,536 | Sparse expiry | block tree | 0.0245 | 0.0300 | 1.222 |
| 1,048,576 | Dense renewal | scan | 12.051 | 18.593 | 1.543 |
| 1,048,576 | Mixed changes | scan | 101.173 | 170.170 | 1.682 |
| 1,048,576 | Scattered stale subset | eager fixed-slot heap | 21.140 | 122.671 | 5.803 |
| 1,048,576 | One active slot per group | eager fixed-slot heap | 16.287 | 14.035 | 0.862 |

Coverage is slower than the fastest measured non-coverage control in **32 of 33**
size/scenario cells. This statement compares observed medians; it is not a
significance test or a universal impossibility result.

The apparent low-occupancy exception is not yet a confirmed win: this round's
heap keeps a node for EVERY fixed slot, including infinity-valued inactive slots.
A practical heap can keep only finite timers. Also, one active slot completes
coverage on every assignment, so a simpler occupancy-aware group bound may
explain the advantage without any historical coverage mechanism.

An independent numeric audit recomputed all 2,673 rows, every rotation position,
33 best-control comparisons, 33 ablations and 297 complete-summary rows. The
apparent winner is noisy: coverage active MAD/median is 17.40% (11.48–19.79 ms),
versus the fixed eager heap's 11.70% (13.96–22.79 ms). Both have zero active
actual-record reads in that case. The observed difference cannot be credited
merely to eliminating record reads, and is not statistically established here.

## C1 succeeded, but its saved reads did not pay for the added writes

For 1,048,576 slots in dense renewal, the candidate performs **zero** active
cleanup record reads; BlockTree performs **3,145,728**. Yet coverage active time
is 18.593 ms versus BlockTree's 14.545 ms (ratio 1.278). At 65,536 slots the
corresponding read counts are 0 versus 983,040 and the time ratio is 1.596.

This falsifies the claim that removing those reads is sufficient to make this
implementation faster. Update/cleanup timing decomposition is consistent with
the additional foreground bookkeeping dominating the saved scan work. We did
not collect hardware performance counters, so this is not an attribution to a
specific instruction, cache level or memory-bus mechanism.

In the 1,048,576-slot scattered-subset trace, both coverage and BlockTree read
67,108,864 actual deadlines during active cleanup. Coverage does not complete
for those mostly cold groups, and it pays additional bookkeeping anyway.
Its active time is 1.659× BlockTree's. Cold anchors and transient early assignment
traces likewise defeat useful certificate elevation.

## Space and deferred work

At 1,048,576 slots the allocated index payload is 655,360 bytes for coverage and
262,144 bytes for BlockTree. Actual-deadline storage is 8,388,608 bytes for both.
These are vector payloads, not RSS or full engine footprints.

The paired active-plus-final-drain median for dense renewal is 27.647 ms for
coverage versus 17.012 ms for scan. For the narrow low-occupancy exception it is
15.764 ms versus 18.175 ms for the fixed-slot eager heap. Final drainage therefore
does not rescue the dense-renewal loss or eliminate the need to investigate the
low-occupancy exception.

## What these results do not establish

This is a sequential fixed-slot deadline component, with densely stored actual
deadlines. It does not test arbitrary keys, large inline payloads, borrowed-value
lifetimes, concurrent callbacks, transactions, dynamically allocated records or
durability. It cannot rank Nazo-state, Valkey, Kevy or complete state engines.
It also does not rule out other implementations or workloads where a coverage
certificate is worthwhile. Tickless wheels and integer tries remain unmeasured.

## Next decisive experiment

1. Add an eager indexed heap containing only finite timer nodes.
2. Add an occupancy-only group tree: when a group has zero/one active timer,
   its bound is exact without a coverage bitmap or historical minimum; otherwise
   retain the ordinary conservative bound and scan when due.
3. Compare the apparent low-occupancy win with these controls, plus dense and
   hot renewal cases, using balanced ordering and a different allowed CPU.
4. Record retained capacity after final drain, because a finite-only heap may
   grow during the trace. Keep setup separate and do not hide reallocations.

This next step tests an actual ambiguity in the evidence, not optional benchmark
expansion. Save this checkpoint before running it.
