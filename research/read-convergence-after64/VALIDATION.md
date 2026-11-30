# Validation and limits

Production subject: `af3f425c13d345e168eddb91dec60ee53baee237` (PR #63).
No production source, root dependency, architecture, TTL, transaction or write
implementation is changed by this research checkpoint.

## Checks actually performed

- Both published #64 archives match their advertised SHA-256. The focused 60
  ordinary-read rows, independent repetitions, ratios and time/CPU arithmetic
  were rechecked. The complete public packages are retained; they are not the
  unavailable original full HDR, raw execution receipts or measured CNB ELFs.
- All 107 original manifest inputs match the pinned Git object. All 43 active
  x86-64 registry dependencies of the acceptance executable were compared with
  their lock-hashed official crate archives, file by file. Five unused target
  packages are explicitly listed, not claimed to have been built or verified.
- Official Kevy source provenance and the physical placement/probe statistics
  were independently checked. The structural helper is never a throughput
  comparator.
- Non-timed hash/Eq counters passed for all 64/256/1024 shard cells, with all
  65,536 payloads checked. A deliberately constant hasher supplied a full-hash
  collision negative control. This does not attack or replace RandomState.
- The existing prepared growth/replacement/expiry/reinsertion regression,
  hash-once/collision regression and shrink/collision/prepared regression all
  passed: **3 selected existing tests**, not a rerun of the full inherited
  production acceptance matrix. See `evidence/prepared-regression.log`.
- The counts diagnostic passes strict Clippy (`-D warnings`), recorded in
  `evidence/counts-clippy.log`.
- The measured prepared diagnostic builds successfully and completes its
  hit/miss/mixed smoke oracles. **Its strict Clippy gate did not pass**: the
  untimed `/proc/self/smaps_rollup` parser has one `collapsible_if` style lint.
  The original failure is retained in `evidence/prepared-clippy.log`. The
  measured source was not edited to conceal this failure or change executable
  identity during collection. No corresponding production lint was introduced.

## Local measurement integrity

`analyze_local.py` independently reconstructs payload checksums, validates
complete payload oracles, source/runner/executable identity, immutable plan
scope and order, process/worker totals, CPU windows and timing arithmetic.
It aggregates four phases of each prepared mode within a PID before taking
paired ratios across five independent PIDs. It never counts phases as
independent repetitions or substitutes cross-query-type comparisons.

The prepared collector session became unavailable after 95 successful complete
receipts. Original attempt 96 may have started; its exit and result are unknown.
This is retained in `evidence/local-prepared/INTERRUPTION.json`. No observed run
was repeated. `continue_prepared.py` executes only the five unobserved tail IDs,
in original order with identical source, executable, plan and arguments, and
persists an attempt marker before execution. The unknown original attempt is
not counted as a successful measurement. Continuation receipts stay labelled.

The complete analyzer report gives actual completion and 50 ms CPU/wall phase
qualification; adverse observations and any short phases remain in the tables.
There was no selection by an observed performance outcome and no favorable
rerun policy. The source/ELF/plan hashes are unchanged across continuation.

## Hardware and scope limits

Visible guest CPU is AMD EPYC 7763. Hardware PMU events return ENOENT; software
task-clock works. Physical core topology, cgroup quotas, host exclusivity and
cache/coherence cycle shares are unknown. A shared `flock` serializes cooperating
benchmarks and compilations; it does not certify exclusive hardware.

The new official comparator panel is throughput only. No new local ordinary
read P99/P99.9 is inferred. Prepared measures single-thread CPU/wall with full
64-byte payload consumption and a fixed shuffled stable-key model. It supplies
neither real production traces, concurrent mixed-write prepared behavior nor
prepared tail-latency evidence.

Raw local receipts, all stdout/stderr, immutable plans, analysis outputs and
the actual executed unstripped ELFs are retained with SHA-256 inventories.
The separately built observer executable was not used in this round and is
not presented as new observer evidence.

S's independent acceptance status is documented separately in the main report
and the inherited S review. Passing fault/correctness checks alone does not
grant a general performance improvement or authorize replacing the frozen
production candidate.
