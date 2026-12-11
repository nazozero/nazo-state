# Hot24 independent metrics reader v1

This is the numerical component of the original-evidence audit. It has not read a real hot measurement. It never imports the producer, launches a product, reads an ELF body or accepts a candidate.

Use `audit_metrics(evidence, frozen_contract, observation_refs=None)`. The separate outer audit owns archive integrity, exact source/compiler/ELF identity, process provenance, functional/oracle/transport checks and persistence. The reader independently enumerates all fixed observations and calculates histogram percentiles, command/query denominators, each real process cost, six paired ratios and the AA-to-AB numerical decision.

`evidence` supplies relative names and read/json/body methods. It can read directly from the original archive cache; no second archive extraction is needed. `DirectoryEvidence` is available for local/synthetic use. The source code and small JSON contract define the exact interface. Only corrected full contract `f429…` is accepted.

The output preserves each known adverse ratio, threshold regression, unknown pair, missing window and per-role same-ELF hint. The `no_arithmetic_verification_errors` flag is not completeness: an empty failed prefix has no measurements to validate. Missing outer gates never become success. Same client ELF never proves identical full execution.

## Frozen validation

The 60-case receipt belongs to module `9cd576cb…`, preserved in `original-db5-preparation`. The source-publication transition at `15e46fab…` changed only full-contract identity handling; all other 20 function/class bodies stayed unchanged. Three focused complete-unknown-AA/forbidden-AB/partial-prefix models passed there using `f429…`. Final `0a42ccb8…` narrows only two identity sets to `f429…`; every function/class body is identical to `15e46fab…`, and six focused identity checks pass. The original `db5…` zero-build failure belongs to the separate outer prefix reader and is rejected by this metrics module. Receipts remain separate; the 60 cases were not falsely relabeled as a repeat on the final source.

Reproducible synthetic command (no product execution):

```sh
taskset -c 6-8 env PYTHONDONTWRITEBYTECODE=1 python3 hot_metrics_models_v1.py --contract /absolute/path/to/frozen/contract.json --output /new/path/models.json
```

Focused schedule command:

```sh
taskset -c 6-8 env PYTHONDONTWRITEBYTECODE=1 python3 hot_metrics_schedule_models_v1.py /absolute/path/to/frozen/contract.json /new/path/schedule-models.json
```

Original process CPU includes the driver/control work inside its before/after interval. RSS/PSS are sequential phase snapshots. SET throughput and CPU count both commands while its P99 describes the complete two-command batch. These definitions are kept unchanged.

## Histogram elapsed correction

Independent review found that the prior `0a42…` reader could accept a histogram whose bucket minima summed to more than the entire measured window, despite consistent counts and percentiles. That exact reader is preserved in `pre-elapsed-bound-0a42`. Current `045ba397…` adds only the necessary lower-sum check (one nanosecond floating boundary allowance). It uses bucket minima, never the upper-bound percentile as a sample duration estimate, and adds no hard MAX_MS ceiling.

The focused nine-case receipt proves the old reader accepted the unchanged synthetic counterexample and the current reader rejects it. Equality, the one-nanosecond boundary, a coarse bucket whose upper exceeds elapsed, a valid six-pair schedule and a late final batch are retained as legal controls. Earlier model runs remain separately bound to their original code. No real hot output was read.
