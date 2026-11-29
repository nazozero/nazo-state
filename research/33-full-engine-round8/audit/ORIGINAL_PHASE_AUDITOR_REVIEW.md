# Independent review of the original callback-phase auditor

**PASS, with the one observed output defect corrected before the real-data
audit.** This review covers the auditor implementation and seven small numeric
fixtures. It does not claim that the future 34-process campaign has passed its
audit, and it executed no benchmark.

The reviewed final `audit_original_phases.py` SHA-256 is
`800142cc1dcf00f8edd5757429c6ace05a895f3eb3ddfe2b51536c359b1650f7`.
The actual fixture execution and bindings are recorded in
[ORIGINAL_PHASE_AUDITOR_REVIEW.json](ORIGINAL_PHASE_AUDITOR_REVIEW.json), SHA-256
`aaeffb321becc86e8d5825df8b64e35d5a37ffe41ff8dffde6291b67f2ddc8f6`.
The execution interval was 2026-11-29T18:28:21.567214Z through
18:28:21.587884Z. The reviewer did not edit the auditor source.

## Final revision checked

The predecessor was SHA-256
`217092335d57b4cb2f89b688681c3a3e7537d4d5b9a7f823a19df0a642fa6ff1`.
The only revision sets the three unavailable bytes SET phase totals in
`all_sample_sum_ns` to `null`. Their previous zero values came from summing empty
histograms and incorrectly implied measured zero duration. Whole-operation wall
and CPU totals remain available. Joint stage totals and stage fractions were
already null for these samples.

Reversing exactly this output-expression change reconstructs the predecessor
SHA-256. Work counts, acceptance conditions, source/lock/archive validation,
CSV reconstruction and workload execution remain unchanged. The JSON receipt
contains the complete narrow diff.

## Actual synthetic admission

The fixtures are constructed in memory from two complete joint samples and
independently constructed exact-bin histograms. They do not import the runner or
launch a harness. Each rejection changes one property of the accepted fixture.

| Fixture | Expected result | Actual result |
| --- | --- | --- |
| Native read samples, with an empty write role | Accept two reads and zero writes | Accepted |
| Bytes SET, both callbacks unavailable | Accept null stage sums; retain wall 16 ns and CPU 9 ns | Accepted with those exact values |
| Reverse the retained wall ranks | Reject | `read: retained wall ranks differ` |
| Break one joint stage/wall sum | Reject | `joint stages do not conserve wall` |
| Invent a CPU value absent from its marginal histogram | Reject | `joint values exceed marginal frequency` |
| Claim bytes SET callback coverage | Reject | `write: callback coverage or systematic sample count differs` |
| Replace one unavailable SET stage with zero | Reject | `byte SET callback must be unavailable` |

The small numbers in this table are synthetic fixture values, not observations
from either diagnostic campaign. Full inputs and returned assertions are saved
in the JSON receipt.

## Source and numerical checks

The auditor independently reconstructs the systematic sample count for each
role from each job's exact worker count, per-worker operations and read fraction.
Its missing-callback rule matches the SHA-bound harness: bytes SET has no
callback boundary, while sampled reads and native callbacks have complete
boundaries. Empty roles remain empty. No diagnostic role is admitted for a
population P99.9 claim.

The separately authored numeric core checks exact histogram bins, counts and
nearest ranks. The phase-specific layer checks weighted conservation of all
observed stage totals, the true 64 greatest wall ranks (including repeated
values), each complete joint sample's stage sum, and the joint values' marginal
frequencies. It does not add independent stage percentiles. Whole-operation CPU
may exceed the recorded wall interval because those clocks use different
boundaries; the auditor does not reject that observation or clamp it.

The reviewed source binds the frozen plan, phases ELF, runner and build source
manifest. It links each raw stdout digest to its immutable compressed record,
ordered attempt ledger, canonical archive and receipt. It reconstructs every CSV
cell using the independent numeric core, without importing the runner's
flattening logic. Exact job arguments, completion/oracle checks, restored child
affinity and worker pinning are checked before interpreting the diagnostic
fields.

The shared advisory-lock protocol covers each full child process. The auditor
checks recorded lock identity, UTC ordering and the same lock protocol across
the campaign. The recorded release boundary precedes ledger persistence and the
actual unlock; it is not an exact unlock timestamp. This protocol establishes
cooperation among participating runners, not physical host exclusivity.

## Limits retained for interpretation

- This receipt tests the audit implementation; the parent must separately run
  it against all 34 actual records and retain that result.
- Complete joint associations are captured by the source-bound harness as
  `Sample` objects. Marginal histograms alone cannot reconstruct an arbitrary
  historical joint association.
- Fixed 1-in-1024 sampling can alias deterministic role/key traces. Sampled
  quantiles and top64 weights describe the observed diagnostic samples.
- Pre-callback includes hashing, admission and lookup. Post-callback includes
  publication, unlocking, synchronous retirement and return work. Neither is a
  direct measure of lock waiting.
- CPU and wall observations have different boundaries. Their residual is not
  exact blocked time, and this audit supplies no cache-coherence or PMU evidence.

No remaining implementation blocker was found in this scope.
