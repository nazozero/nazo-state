# C1 table generation contract

`build_c1_measurements.py` is prepared before the suffix completes. It must only
run after `audit_io_recovery.py` produces its final independent audit. It does
not run a benchmark or read large record archives. It consumes the audit's small
`summary.csv`, `paired_summary.csv`, `attempt-ledger.json` and
`IO_RECOVERY_AUDIT.json`, checking their bound hashes first.

Run after the suffix and gap audit finish:

```sh
python3 research/33-full-engine-round8/audit/build_c1_measurements.py
```

The generator holds the common timing flock and pins its work to the coordinator
CPU. Default input is `/tmp/nazo-p8-io-audit-9a14c82de1a3`. `--audit-dir` can point
to a relocated copy with the same identities. The default outputs are:

- `research/33-full-engine-round8/MEASUREMENTS_C1.md`.
- `research/33-full-engine-round8/results/processed-c1/C1_OBSERVATIONS.csv`:
  byte-identical copy of all 281 available observations.
- `C1_SUMMARY.csv`: 188 rows, one for every case/backend/phase/segment, including
  all 47 case/backend combinations in both segments and both passes.
- `C1_PAIRS.csv`: byte-identical copy of all 186 pair rows, including the one
  explicitly unavailable pair involving 164/165.
- `C1_RECEIPT.json`: input/output identities, generation rules and coverage.

No existing report is overwritten. No observation is removed by its speed,
CPU use or latency. ID 164 remains unavailable, not reconstructed from another
repeat. No statistic pools original and recovered segments, and throughput
and latency passes are kept separate. The original unlocked prefix is clearly
marked nonexclusive observational evidence, with no causal adoption claim.
Every locked-segment throughput row contains **only repeat 2, n=1**.

The CSV reports median, minimum, maximum and number of available observations
for each metric within its group. This includes phase throughput and CPU,
read/write P50/P95/P99/P99.9/max and samples, setup/prepare/validation/drain/Drop,
whole lifecycle CPU/wall time, worker CPU and switches, lag/finish spread and
process memory snapshots. Per-role sample counts remain explicitly mapped to
their individual repeats. P99.9 admission is inherited from the independent
per-run audit; empty roles and unavailable quantiles stay empty. Quantile
summaries are ranges of per-run quantiles, never quantiles of merged histograms.

The Markdown includes every backend in every case for separate throughput/CPU
and read/write P99/P99.9 tables in each segment. Lifecycle and scheduler details
are retained completely in the CSV with measurement-scope explanations in the
report. Ratios remain paired by case, pass, repeat and common segment. Backend
group medians with different available repeat sets are not used to create new
ratios. The report does not provide the final candidate recommendation; that
requires separately controlled evidence and correctness gates.
