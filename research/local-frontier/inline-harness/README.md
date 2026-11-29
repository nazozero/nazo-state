# Targeted inline followup

The complete round-six 14-condition campaign is preserved at
`../results/campaign`. It found a large hot-read advantage in the simpler
Scoped admission protocol, while ordinary mixed operations and pure writes
often favored the actual Baseline. This followup asks one narrower question:
does the same distributed scoped admission remain useful after removing the
per-value native Node allocation and storing values inline as Baseline does?
It does not redefine the earlier matrix or discard its negative observations.

## Matched workload and controls

`src/main.rs` is copied from the workload frozen at
`e6365ab504eba8e254b7bf10d09a447700c22b2b`, with only Store/Client backend adapter
changes. The native payload, callbacks, key selection, common start epoch,
warmup, timing, sample admission, output schema and lifecycle endpoints remain
the same. `fn shard` and everything after it are unchanged apart from rustfmt
whitespace if required. All three variants are compiled into one executable:

- `baseline`: actual production `nazo_state::Store`, inline records and
  parking_lot RwLock admission.
- `scoped`: the original round-six `local_frontier_research::Mode::Scoped`,
  with its separately allocated native Node. This preserves the prior control.
- `inline`: `local_frontier_inline::Store`, inline records with the existing
  distributed scoped reader protocol and a TTAS writer gate. It has no
  projected pointer slots, per-value Node, exact-death wait or retirement queue.

The distributed protocol still needs exclusive participant registration,
per-shard per-participant storage and an O(P) writer admission scan. It is
blocking, has no fairness bound, and forbids same-store callback reentrancy.
No escaping borrowed snapshot or lock-free guarantee is introduced.

| Condition | Keys | Value bytes | Readers | Writers | Access |
|---|---:|---:|---:|---:|---|
| read7_hot1024 | 1,024 | 64 | 7 | 0 | Point, one hot key |
| read1024 | 1,024 | 64 | 3 | 0 | Point, readers sweep all keys |
| disjoint4_1024 | 1,024 | 64 | 0 | 4 | Point, disjoint writer shards |
| mixed3r4w_disjoint | 1,024 | 64 | 3 | 4 | Point, disjoint writer shards |
| hot4_1024 | 1,024 | 64 | 0 | 4 | Point, one hot key |
| pair_hot | 1,024 | 64 | 3 | 4 | Two-key atomic transactions, one hot pair |

The six conditions were selected after seeing the complete prior campaign.
They include the major positive witnesses, the ordinary mixed regression and
pure-write controls. This is a targeted followup, not an independent random
sample of applications or a claim of universal improvement. Pair readers use
the actual exclusive transaction API with two Keep results.

## Frozen execution contract

Three repeats, three backends, six conditions and separate throughput/latency
processes yield 108 processes. Each requests a 400-ms common worker window;
the total runner budget is 90 seconds and each child timeout is 30 seconds.
The seeded condition order is fixed with seed 330602. Backend rotation covers
all three positions for each condition across the three repeats. Both passes
alternate order. Every run is retained; no retry substitutes a better result.

The new runner imports the frozen original runner's environment capture and
aggregation functions. Its manifest includes that imported script, all local
harness/inline implementation sources, original prototype library/workload
and their manifests, and the actual Baseline source/manifests. All those files
must be tracked and match HEAD before execution, and their hashes plus the
binary hash are checked again after execution. Inline code review and a remote
source checkpoint are separate required admissions before starting the runner.

```sh
python3 research/local-frontier/inline-harness/run_inline.py \
  --binary research/local-frontier/inline-harness/target/release/bench-inline \
  --rustc /path/to/rust-1.100.0/bin/rustc \
  --out research/local-frontier/inline-harness/results/campaign
```

The native allocation/destruction, timing and sampling caveats in the original
`../EXPERIMENTS.md` continue to apply. Throughput is from unsampled processes;
P95/P99/P99.9 are from separate instrumented processes. Process CPU counts
setup, warmup and quantile processing; lifecycle time runs from the shared
epoch through joins, final validation and current-value destruction. Raw stdout
contains reduced per-role quantiles, not individual latency timestamps. The
`audit_inline.py` adaptation independently reconstructs summary arithmetic and
semantic equations; its author is also the harness author, so the separate
review is required for an independent-researcher assessment.

Comparisons are within this new binary/campaign. A difference from the prior
campaign is not isolated attribution to an algorithm change because code layout,
execution time and shared-host state also differ. Sparse tails, mixed-role
tradeoffs, final Drop outliers and negative results remain reportable outcomes.
