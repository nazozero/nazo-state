# Cost budget gate from measured active traces

This is an **optimistic frozen-other-cost accounting scenario**, computed from
retained measurements. It is not a physical or universal speedup bound, a new
experiment, or a prediction of an implementation's attainable speedup.

The question is deliberately narrow: if all measured active cleanup time became
free, with no added update cost and every other measured cost unchanged, how much
would the active trace improve? This gate helps reject bookkeeping whose likely
cost exceeds the maintenance it could possibly save under those assumptions.

## Calculation and selection

For each scenario at `n = 1,048,576` fixed slots, select the non-coverage control
with the lowest **observed median active elapsed time** in that round. Selection
is among that round's measured controls, not among all possible algorithms. Keep
that one control for every repetition of the scenario.

For each selected run `r`, use its paired CSV fields:

```text
E_r = elapsed_ns
C_r = cleanup_ns
f_r = C_r / E_r
S_free,r = E_r / (E_r - C_r)
```

The tables report `median(E_r)`, `median(f_r)` and `median(S_free,r)` separately.
The speedup column is a **median of per-run ratios**. It is neither a sum of
medians nor a ratio formed by subtracting independently aggregated medians.

`E_r` includes all active updates, active cleanup, dispatch, instrumentation
clocks, output clearing and checksums. `C_r` is the sum of active `collect` call
timings; output checksums outside those call timings remain in `E_r - C_r`.
Final drainage, setup and destruction are excluded from this calculation.
Lifecycle evidence remains in the source CSV and must be considered separately.

## Round 1: all eleven scenarios

Each selected control has nine retained runs. This round contained nine variants,
of which eight are non-coverage controls.

| Scenario | Selected non-coverage control | Median active ms | Median cleanup share | Median `S_free` |
|---|---|---:|---:|---:|
| `cold_anchor` | `scan` | 16.916194 | 21.25319% | 1.269893x |
| `dense_renew` | `scan` | 12.051384 | 21.40764% | 1.272388x |
| `hot_renew` | `block_tree` | 13.312455 | 0.12784% | 1.001280x |
| `long_pause` | `scan` | 34.372288 | 16.41815% | 1.196432x |
| `mass_expiry` | `scan` | 23.206546 | 28.39738% | 1.396597x |
| `mixed` | `scan` | 101.172604 | 67.35302% | 3.063071x |
| `poisoned_epoch` | `scan` | 11.534067 | 21.35213% | 1.271490x |
| `sparse` | `block_tree` | 0.039228 | 62.91777% | 2.696710x |
| `sparse_occupancy` | `eager_heap` | 16.286637 | 0.02472% | 1.000247x |
| `stale_clustered` | `block_tree` | 3.861584 | 18.78735% | 1.231335x |
| `stale_scattered` | `eager_heap` | 21.139877 | 0.02391% | 1.000239x |

The large relative figure for `sparse` accompanies a median entire active trace
of only **39.228 microseconds**. Instrumentation and run variation matter at
this duration. The nine paired ratios ranged from 1.477865x to 2.891673x; the
table is not a confidence interval or evidence of a stable primitive latency.
For `mixed`, the paired ratios ranged from 1.894656x to 3.493037x.

## Round 2: stronger controls in three selected scenarios

This round added a finite-node eager heap and an occupancy-only group tree. Each
selected control has eleven retained runs, among eleven variants with ten
non-coverage controls. Selection is recomputed within round 2; these rows are
not pooled with round 1.

| Scenario | Selected non-coverage control | Median active ms | Median cleanup share | Median `S_free` |
|---|---|---:|---:|---:|
| `dense_renew` | `scan` | 11.920517 | 24.27860% | 1.320631x |
| `hot_renew` | `lazy_tree` | 12.806582 | 0.17090% | 1.001712x |
| `sparse_occupancy` | `occupancy_tree` | 12.099766 | 0.04475% | 1.000448x |

The paired ratio ranges are 1.254046x–1.364939x, 1.001376x–1.002259x, and
1.000412x–1.000531x respectively. These are observed ranges, not uncertainty
intervals for a population parameter.

## Decision implied by this gate

Broad bookkeeping on every update cannot plausibly repay itself **through
maintenance savings alone** where the selected control spends almost no active
time on maintenance. This applies to `hot_renew`, `sparse_occupancy` and
`stale_scattered` in the retained traces. A representation could still improve
foreground work; that is a different mechanism and must be measured directly.
In particular, round 1's `sparse_occupancy` comparison cannot attribute a
substantial advantage to eliminating active cleanup when that cleanup accounts
for only 0.02472% of the selected control's measured active time.

More explicitly, if a candidate adds total update overhead `A_r` while somehow
removing all `C_r`, this frozen-cost model gives
`E_r / (E_r - C_r + A_r)`. Any `A_r >= C_r` eliminates the modeled gain. Real
changes can also alter caching, scheduling, instruction selection and other
terms; those interactions are outside this accounting scenario.

`mixed` may justify a separate research question because cleanup occupies a
large measured share. It is not permission to count all of that share as
avoidable work: cleanup includes required exact expiration, record updates and
output emission. Making all of it free is deliberately unrealistic. The next
question should identify redundant inspections or unnecessary metadata traffic,
retain the required output work, and charge all added update costs.

Dense renewal and related cases have some budget, but the modeled gain is about
1.2–1.3x in these observations even before charging new bookkeeping. Final drain
can change the complete lifecycle comparison, so this active-phase gate cannot
replace lifecycle measurements.

## Required output versus non-output inspections in the mixed trace

The first continuation step for issue #13 separates two logical counts without
pretending that every non-output inspection is removable. In round1's
n=1,048,576 mixed trace, every variant performs 4,194,240 assignments, 64 active
collections and **1,891,319 exact active emissions**, then drains another
533,150 records. The explicit append-to-Vec output contract entails that many
active output elements; this required output work remains even if membership
can be decided entirely from an index.

| Measured variant | Active record inspections | Active emissions | Metadata payload bytes | Active median ms |
|---|---:|---:|---:|---:|
| Scan | 67,108,864 | 1,891,319 | 8 | 101.172604 |
| BlockTree | 57,007,424 | 1,891,319 | 262,144 | 126.010845 |
| LazyTree | 2,923,923 | 1,891,319 | 16,777,216 | 481.683770 |
| EagerTree | 1,891,319 | 1,891,319 | 16,777,216 | 499.887917 |

Source counts: [round1/work.csv](results/round1/work.csv); times are the same
round1 timing aggregates identified below. Scan performs **65,217,545** record
inspections that emit no record. This is a count of observed non-output work,
not a proof that it can be eliminated without replacement cost. Some information
is needed to certify absence, and eager metadata maintenance can acquire it
elsewhere. Nor is one actual-record inspection per emitted identity universally
required: an exact heap can already know its deadline. Output elements and
actual-deadline reads are distinct cost units.

The table makes the next gate stricter: familiar trees already remove most of
those inspections and are still much slower in this trace. A proposal merely
reducing actual reads has not distinguished itself. It must account for update
bookkeeping, metadata access/locality, necessary emissions, initialization and
final drainage together. Tickless wheels and integer-priority structures remain
unmeasured here; first determine which established control best fits the exact
operation model before calling a residual tradeoff novel.

## Evidence identity

Both rounds report `rustc 1.100.0 (0ef1bc386 2026-11-09)`. Source commits, binary
identities and commands are recorded in each round's environment file.

### Round 1

- Timing input: [results/round1/timings.csv](results/round1/timings.csv), 2,673 data rows.
- Environment: [results/round1/environment.json](results/round1/environment.json).
- Source commit: `a3263478b8bbd093a6e593ce64d702f080c7c446`.
- Timing CSV SHA-256: `6c7e3e9e0b7156e14242af32fa1c35ef06d9521fec43bca42d3ed6e54c7bbb22`.
- Benchmark binary SHA-256: `48020015438795ffa1d44fafc4d3a602b5938dbf2bca2aa73c9be4e62ba22bcd`.

### Round 2

- Timing input: [results/round2/timings.csv](results/round2/timings.csv), 363 data rows.
- Environment: [results/round2/environment.json](results/round2/environment.json).
- Source commit: `2c3ea0cba241b79029218a9138df04b04d465b12`.
- Timing CSV SHA-256: `cc6b527eca478f60afd2be073e715fa4f20f208a5893ac6c4dce7e6e00a16904`.
- Benchmark binary SHA-256: `4d19621cc31b02850a51a829556d4a7d6b144872a3ba92ed7f72934bf075bd05`.

## Reproduce the arithmetic

Run from the repository root. This reads the retained CSVs only; it does not run
any benchmark. The observed-median selection and paired calculations are shown
explicitly.

```python
import csv
import hashlib
from collections import defaultdict
from pathlib import Path
from statistics import median

root = Path("research/independent-state-model/results")
hashes = {
    "round1": "6c7e3e9e0b7156e14242af32fa1c35ef06d9521fec43bca42d3ed6e54c7bbb22",
    "round2": "cc6b527eca478f60afd2be073e715fa4f20f208a5893ac6c4dce7e6e00a16904",
}
for stage, digest in hashes.items():
    path = root / stage / "timings.csv"
    assert hashlib.sha256(path.read_bytes()).hexdigest() == digest
    groups = defaultdict(list)
    with path.open() as stream:
        for row in csv.DictReader(stream):
            if int(row["n"]) == 1_048_576 and row["kind"] != "coverage_tree":
                groups[row["scenario"], row["kind"]].append(row)
    for scenario in sorted({s for s, _ in groups}):
        kinds = [k for s, k in groups if s == scenario]
        best = min(kinds, key=lambda k: median(
            int(r["elapsed_ns"]) for r in groups[scenario, k]))
        pairs = [(int(r["elapsed_ns"]), int(r["cleanup_ns"]))
                 for r in groups[scenario, best]]
        assert all(0 <= c < e for e, c in pairs)
        print(stage, scenario, best, len(pairs),
              f"active_ms={median(e for e, _ in pairs) / 1e6:.6f}",
              f"cleanup_pct={100 * median(c/e for e, c in pairs):.5f}",
              f"free_cleanup_ratio={median(e/(e-c) for e, c in pairs):.6f}")
```
