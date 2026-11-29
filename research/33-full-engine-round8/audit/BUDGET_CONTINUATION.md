# Conditional execution-budget extension

This mechanism exists only to finish the already frozen 282-job plan if the
initial runner actually exhausts its 1,800-second operational budget. It changes
execution time available, not the research matrix, operation counts, order,
arguments, compiler, source or executable. It is unused if the initial campaign
finishes. No continuation was launched while writing this document.

## Admission and refusal

`continue_campaign.py run` requires a finished original receipt. It then reads
the complete retained original archive and verifies every attempted job, stdout
hash, role/worker count, exact histogram, formula and summary cell using the
independent audit primitives. The original records must be exactly a successful
prefix of the original plan. Its only failure entry must be the literal total
budget stop, with the ID of the first unattempted job. Actual runner wall time
must have reached the original budget. Any attempted process error, timeout,
missing result, changed source/ELF or different job causes refusal.

The suffix is determined only by that verified prefix length. No latency,
throughput, comparison outcome or preferred backend affects selection. The
script cannot rerun attempted jobs. An existing remainder directory causes
refusal, including after an interrupted continuation. It provides no selective
retry or automatic second extension.

## Existing executable binding

The original `PLAN.json`, `BUILD_normal.json`, runner, source and ELF remain
unchanged. The unchanged runner requires its execution plan SHA to match its
input binding, so the script creates:

- `results/remainder/remaining-plan.json`: the exact original `jobs[N:]`, with
  its execution count, summed operations and additional time budget, while
  retaining the original cases and all scientific settings.
- `results/remainder/existing-binary-binding.json`: a receipt explicitly marked
  `not_a_build=true`. Source hashes, commit, compiler, features and executable
  identity are copied unchanged from the original build receipt. It references
  that receipt by path and SHA. It contains no fabricated compilation command,
  duration or build log.
- `results/remainder/runtime-extension.json`: the original segment receipt and
  hashes, preserved budget-stop event, already attempted IDs, remaining IDs,
  both plan identities, original build identity and the budget extension.

The script then invokes the original runner in the fresh remainder directory.
The runner retains every suffix observation and failure under its usual rules.
`continuation-exit.json` records the actual command and exit. A failed remainder
cannot be merged as a complete campaign.

After the original runner has actually stopped for budget alone, run from the
repository root:

```sh
python3 research/33-full-engine-round8/audit/continue_campaign.py run \
  --additional-budget-seconds 1800
```

The default original segment is `results/campaign`; no active archive should
be passed to the script. The receipt prerequisite prevents starting it while
that segment is still running.

## Lossless union and independent audit

After a successful remainder, create a new union without running the engine:

```sh
python3 research/33-full-engine-round8/audit/continue_campaign.py merge
python3 research/33-full-engine-round8/audit/audit_campaign.py \
  --campaign research/33-full-engine-round8/results/union \
  --build-receipt research/33-full-engine-round8/audit/BUILD_normal.json \
  --output research/33-full-engine-round8/audit/CAMPAIGN_AUDIT.json
```

The union archive is the byte-for-byte concatenation of the two existing gzip
members. Decompression therefore yields the untouched original JSONL prefix
followed by the untouched suffix. The CSV likewise concatenates the original
rows in order and retains one identical header. No record is regenerated,
reordered, replaced, averaged or discarded. Both original directories remain.

The union manifest embeds both segment receipts and binds their actual files
by SHA. The union receipt explicitly declares `execution_budget_extended=true`,
the initial segment's `complete=false`, and the original budget-stop event.
Its empty `failures` list means no attempted process failed; it does not erase
the preserved operational stop. Its `wall_seconds` is the sum of the two runner
intervals, excluding the gap between segments, and says so in the receipt.

The independent auditor still checks against the original 282-job plan and the
original build receipt. It additionally re-reads both segments, verifies their
raw/encoded hashes and receipt states, proves that the union is their exact
compressed-byte and CSV concatenation, checks the precise prefix/suffix split,
checks that the remaining plan changes no scientific configuration, and verifies
that the derived binding describes reuse of the original executable. The audit
output reports the extension and segment counts explicitly.

## Reporting requirement

If used, the research report must disclose that the initial operational budget
was extended to finish previously unstarted fixed-plan jobs. The original
budget-stop record remains part of the evidence. The experiment then has two
execution segments separated by an interruption, which is relevant context for
environment drift. Completion cannot be described as all 282 jobs running
within the original uninterrupted 1,800-second budget. The operational budget
is not itself a performance result or an exclusion rule for unfavorable cells.
