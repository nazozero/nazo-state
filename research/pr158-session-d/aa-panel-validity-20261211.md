# A/A attribution must include whole-panel integrity

This is an analysis-report correction. It changes no production source, driver,
measurement, pairing, threshold, sample floor, or performance workflow. The
already published bridge study `74644443e79e3129766936d0fdda37b90455fe1e` and
run `48776731625` retain their original analyzer and original output. Do not
repeat that experiment to obtain this correction; reanalyze its same raw data
and identify both analyzer versions in the resulting receipt.

## Defect and correction

The first analyzer calculated an A/A case's attribution gate from valid pairs
and metric medians before determining validity of the entire panel. A missing
or invalid `complete.json` could invalidate the panel while all individually
observed pairs remained valid. In that situation the overall analysis already
exited 1, but the per-case gate and the corresponding A/B attribution fields
could incorrectly say passed.

After whole-panel validation, every A/A gate now also requires `panel.valid`.
Each gate retains `panel_valid` and a copy of `panel_errors`. The existing
metric decisions and every adverse pair remain available even when panel
integrity prevents attribution. A/B uses that corrected gate without changing
any numeric observation or subtracting A/A.

## Actual retained-data positive and negative verification

Verification used the actual hook-repeat raw artifact from run `48766764851`,
ZIP SHA256
`e3eecac34efb9905910442ab48e0c6b2dcf9e9bf52a0f015c29b52046b5f0e64`.
The complete input has 96 A/A cells and 96 A/B cells, eight cases per panel,
and six paired blocks per case. For the negative control, only the A/A
metadata, plan, runs JSONL and 96 original driver stdout files were copied to
a separate directory; its `complete.json` alone was omitted. The original
A/B panel was read unchanged. The small negative fixture occupies 6,617,009
bytes. No ELF, compilation, service or new timing was executed.

| Analyzer and input | Exit | Overall valid | A/A panel valid | A/A gates passed | A/B cases attributed |
|---|---:|---|---|---:|---:|
| Before, complete raw data | 0 | true | true | 8/8 | 8/8 |
| After, complete raw data | 0 | true | true | 8/8 | 8/8 |
| Before, A/A completion receipt absent | 1 | false | false | 8/8 (incorrect report) | 8/8 (incorrect report) |
| After, A/A completion receipt absent | 1 | false | false | 0/8 | 0/8 |

All four analyses retained all 192 cells. All recomputed measurements, paired
ratios, all-round statistics and sample-count reports are exactly equal across
the four outputs. The original metric medians still satisfy their thresholds
in the controlled negative; loss of panel integrity is the sole reason its
corrected gates fail. The completion error is retained in every affected gate.
All 200 original input members' byte counts and SHA256 digests were identical
before and after the verification.

Analyzer identities:

- Published before: SHA256 `2abeca2dfcd79247b1700c55d0c8a44c2c583c2640c0974018def3508e6fd7aa`.
- Corrected after: SHA256 `46726540d0535a0135e73519303e4aa4aa338092b2b093db70593267d9603696`.

The independent audit packet retains both command receipts, raw analysis
stdout/stderr, four complete summaries, the prior analyzer, the validation
script, original input hashes, and the controlled copied fixture under
`ci-continuation/aa-panel-validity` in the session's evidence directory. These
are pure analysis checks; the missing-completion condition is a deliberately
constructed evidence-integrity failure, not an observed failure of the original
hook-repeat run.
