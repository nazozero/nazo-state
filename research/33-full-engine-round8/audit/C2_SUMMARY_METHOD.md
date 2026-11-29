# C2 measurement summary preparation

`scripts/summarize_c2.py` is a small standard-library analysis step for the
**completed and independently audited** C2 panel. Preparation used only the
frozen plan and synthetic rows. It did not inspect any live C1 or C2 measurement
record, rebuild an ELF, or run a benchmark.

## Admission and retained evidence

The script requires the passed independent C2 audit, binds the exact plan,
existing-ELF build binding, controller, ELF and independent numerical-audit
source hashes, and checks the completed campaign receipt before opening its
summary CSV. The CSV must match both audited hashes and contain all 144 planned
rows: eight conditions, three variants, three repeats and both passes. It does
not import the runner or harness, read the large archive, change any recorded
observation, or accept a partial panel. Exact histogram verification remains the
independent auditor's responsibility.

The three variants are F7 (`baseline`), C1 (`retirement`) and C2 (`candidate`)
within this same frozen C2 ELF. The original observational C1 campaign is not an
input or prerequisite. `BUILD_NORMAL_BINDING.json` is a schema view of the
existing author build, not a new build; the post-build commit binding retains
the actual source chronology.

## Arithmetic and reporting

For every condition, pass and repeat, the script directly computes C1/F7,
C2/C1 and C2/F7. It retains each numerator, denominator, delta and ratio. Median,
minimum and maximum are then computed across the three direct paired ratios.
It never multiplies median ratios or replaces the direct observations with a
ratio of separately aggregated values.

The main tables show throughput and process CPU per operation from the
throughput pass, and read/write P99 and admitted P99.9 from the separate latency
pass. JSON also keeps P50/P95/max, worker CPU, context switches per million
operations, start-lag and finish-spread fractions, process CPU/wall ratio, Store
lifecycle clocks and pre-Drop PSS/private-dirty memory. Scheduling and lifecycle
context metrics have no built-in “better” direction.

An absent role or inadmissible P99.9 remains null. A zero denominator produces a
null ratio while retaining operands and any finite delta. A metric receives no
three-repeat median/range unless all three ratios are defined. All adverse and
mixed directions are retained. The Markdown table includes every condition and
comparison, including those with no worse repeat; it does not select winners.
Ranges describe three observations and are not confidence intervals.

The synthetic fixture deliberately produces median C1/F7 = 2 and C2/C1 = 2,
while direct median C2/F7 = 1. This catches the invalid shortcut of multiplying
the first two medians. Other checks reject missing/duplicated rows and an
unpassed audit, retain a zero denominator, preserve mixed adverse directions,
and keep absent-role and sub-100,000-sample P99.9 values unavailable. The fixture
contains all 144 plan-shaped rows but no real performance observations.

## Lifecycle and inference boundaries

Store lifecycle spans **Store construction through Store Drop**, including
preload, warmup, worker lifecycle, validation and pre-Drop memory observation.
It excludes pre-generated keys/expected/byte fixture buffers and post-Drop
histogram aggregation/JSON output. Memory snapshots still include fixtures and
latency vectors.

Full-process advisory flock coverage is not proof of physical host exclusivity.
CPU and scheduling counters do not measure cache-coherence traffic or pure lock
waiting. Closed-loop service-time percentiles do not establish an offered-load
SLO. Fixed adjacent shard-pair transactions are not arbitrary partially
overlapping transaction sets. Three repetitions support descriptive comparison,
not a significance or universality claim.

## Commands

The preparation check reads only the frozen plan:

```sh
taskset -c 0 python3 research/33-full-engine-round8/scripts/summarize_c2.py --self-test
```

After the full campaign finishes, first run the independently reviewed auditor
under the common lock as described in `LOCKED_RUNNER_REVIEW.md`. Then summarize
only that audited directory:

```sh
taskset -c 0 python3 research/33-full-engine-round8/scripts/summarize_c2.py \
  --campaign /path/to/completed-c2 \
  --audit /path/to/passed-independent-c2-audit.json \
  --output /path/to/new-c2-summary
```

The output directory must be new. `SUMMARY.md` provides the readable complete
tables; `summary.json` retains all repeat values, ratios, null reasons, metric
definitions and input hashes. These are derived views. Keep the complete audited
archive and its receipt so every tail sample and adverse observation remains
recoverable.
