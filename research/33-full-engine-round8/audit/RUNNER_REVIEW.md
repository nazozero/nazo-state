# Independent runner and plan review

## Status after the actual interruption

The initial source-level admission below did not establish shared-host timing
isolation. The executed original campaign lacked the common timing flock and
then failed with ENOSPC during result archival. IDs 000–163 are retained as
nonexclusive observational results; ID 164 was attempted but its result is
unavailable. No complete original-campaign or causal-adoption claim is admitted.
The source review is retained as history, including this correction. The
separate I/O recovery, unavailable-attempt ledger and later lock-protocol
amendment are documented in `IO_RECOVERY_PROTOCOL.md`.

## Decision before timing

**Admitted for the stated finite, closed-loop whole-operation campaign after two
small runner fixes.** This is an internal independent review: the reviewer wrote
the separate allocation census and Kevy source comparison, but did not implement
the campaign runner or performance harness. It is not external certification and
does not establish performance before the campaign is run.

Reviewed artifacts:

- `PLAN.json`, SHA-256
  `176b4f5de980318943cbf8b4f7daf375713211649e62d748eeba7f1b596ffe8f`.
- `scripts/run_campaign.py`, SHA-256
  `314fa355081e8d4c2aafc5ccb682f5069de750e9e39f18a4f8830b899218daf2`.
- `harness/src/main.rs` and `audit/BUILD_normal.json` at source commit
  `68c0777e523d7790cf0be2b379184b6be9d8baa6`.
- Normal release ELF SHA-256
  `8c8cb5c1cc8a70685340c944b5b7c488a0cc4c192c8f7d0d7fc493ebecac1775`.

The build receipt declares `features=[]`; the normal campaign must have both
`census=null` and `phases=null` in every observed row. The separately built
diagnostic executable is inadmissible as a normal throughput/latency result.

## Finite plan and retention

Independent enumeration of the case declarations and job list found **21 cases,
47 backend/case combinations, 3 repetitions, 2 passes, 282 processes and
1,336,800,000 timed logical operations**. Each job's full argv exactly matches its
case definition. Job IDs are unique and ordered; the case/backend/pass/repeat
Cartesian product contains exactly one job for every declared combination.

One logical operation is the full selected point call, atomic pair call, or
atomic delete/insert churn call. A pair is not counted as two public operations,
and a churn cycle is not split into an independently counted delete and insert.
The total includes both throughput and latency passes; it is not a single
throughput numerator spanning all processes.

The runner executes the immutable list serially, with a 90-second per-process
timeout and a 1,800-second total campaign budget. It does not select winners,
replace unfavorable measurements, retry failed jobs or skip a job based on its
performance. The output archive is opened exclusively; an existing archive is
never overwritten or selectively resumed. Timeout/error outputs remain in the
compressed record stream. A budget stop leaves the campaign incomplete, with
unrun work reported; it cannot produce a complete campaign receipt.

Each attempted result retains the planned job, command, exit/error, original
stdout text, stderr text, stdout SHA-256 and runner wall time. The archive also
has compressed and uncompressed SHA-256 values. The CSV contains one row per
successful observation, without aggregation or omission based on a metric.
Malformed or failed observations are retained in the archive and prevent
complete admission even though they cannot become valid summary rows.

These properties describe the runner's own ordinary completion/error paths.
The independent audit also requires every planned result to be present, so an
external kill, disk error or unexpected Python exception cannot silently pass
as a complete campaign. Before timing, a transient full-filesystem condition
was reported to the parent; space recovered before the artifacts were written.

## Correctness checks and measurement scopes

The runner validates argv identity, exact completed read/write counts, successful
engine end-state assertions, affinity success, worker role totals, role sample
counts and complete histogram frequency sums. The independent auditor adds
worker identity/CPU checks, histogram ordering and exact rank recomputation,
formula checks, all summary-cell comparisons, and source/ELF identity checks.

The fixed mix uses a 100-operation permutation in each worker. The auditor
independently enumerates this period with each worker's phase shift rather than
trusting the reported aggregate percentage. All workers finish the specified
count. Throughput is `completed operations * 1e9 / phase_ns`; CPU per operation
is actual process phase CPU divided by those completed operations.

The process phase begins before release of the start barrier and ends after all
worker joins. It therefore includes barrier release, completion/join handling
and worker result construction. Worker CPU intervals are narrower and are
measured separately around their timed loops. Their sum must not be substituted
for the process interval or assumed to equal it. The auditor reports the
process-minus-worker range as a scope diagnostic, without interpreting it as
lock or cache-coherence cost.

Latency passes record all completed operation durations by read/write role.
Exact nanosecond histogram bins recover nearest ranks for P50/P95/P99/max and
the empirical P99.9. Formal `p999_ns` is populated only at 100,000 or more samples
for that role. Empty role distributions have zero samples and blank percentile
cells; throughput passes have no latency samples. No timer subtraction is used.

Resource fields are transcribed precisely, with their original scope retained.
RSS/PSS contains the process, fixtures, threads, allocator and latency sample
buffers. The full lifecycle clock includes engine construction/population,
preparation/warmup, resource observations, phase, validation, explicit drain and
Store Drop. It excludes input-fixture construction and later fixture destruction,
histogram sorting and final JSON serialization. It is not entire-process wall
time or library-only CPU. Kevy's final empty-table cleanup can outlive Store Drop
even after synchronous payload deletion, as documented by `KEVY_SOURCE.md` and
the output's `cleanup_scope`.

## Findings fixed before timing

1. Initial validation checked only `census=null`. It now also requires
   `phases=null`, providing an observed-output check in addition to the build
   receipt's empty feature set.
2. The initial final receipt recorded `binary_unchanged` but omitted that value
   from its `complete` expression. The corrected expression requires
   `binary_unchanged`, unchanged source hashes, every expected completion and no
   failures. Both changes were inspected in the actual runner before admission.

No remaining source-level blocker was found for this declared campaign. This
statement does not accept its performance conclusions in advance.

## Independent archive audit

`audit_campaign.py` does not import the runner's validation/flatten functions or
execute the harness. After completion it reads `runs.jsonl.gz`, `receipt.json`,
`manifest.json`, `summary.csv`, the plan and the normal build receipt. It verifies
all stdout hashes, full record order/coverage, exact-bin sums and quantiles, role
and worker counts, throughput/CPU formulae, every summary CSV cell and all bound
source/ELF identities. The actual ELF is read from its archived absolute path,
including paths outside the repository. If the ELF is later unavailable, an
explicit `--allow-missing-elf` mode reports receipt-only identity rather than
claiming to have re-read its bytes.

```sh
python3 research/33-full-engine-round8/audit/audit_campaign.py \
  --build-receipt research/33-full-engine-round8/audit/BUILD_normal.json \
  --output research/33-full-engine-round8/audit/CAMPAIGN_AUDIT.json
```

The script was syntax-checked before timing. No performance data was generated
by this reviewer. The audit result will be a separate artifact after all runs
complete; this review is not that result.

## Limits retained in any conclusion

The experiment uses finite fixed-work phases. Workers that finish early stop
contending, so the tail of a phase can have lower concurrency. Start lag and
finish spread are retained, but exact fixed mix does not make this an open-loop
arrival test or a stable service SLO. Three repeats supply observed ranges, not
hardware-stability certification. CPU affinity in a shared guest does not prove
physical exclusivity or NUMA placement. Histogram precision and source identity
do not replace unavailable PMU measurements or prove a specific cache-coherence
root cause.

The archive contains success assertions and checksums, not an independently
replayable concurrent history or every final-state vector. The auditor can
verify the accounting and artifact binding; it cannot retroactively execute all
1.3368 billion operations or supply a linearizability proof from aggregate data.
