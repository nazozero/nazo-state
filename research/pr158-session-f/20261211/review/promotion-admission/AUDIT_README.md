# Session F promotion archive audit

This directory holds read-only independent verification of the original
`90e8903944216a7baa6a19cdaa44ac0c41026c92` →
`c1d5c02e95384f30f037295e9aad9ecb622ce59b` correctness study, run
`48812436412`, study `dbd5cb0f9c65c7df7d06bc4907b8c90240e7c1fd`.

## Accepted scope

| Profile | Artifact | Original ZIP bytes | SHA-256 |
|---|---|---:|---|
| debug | 16537493998 | 273833 | `550ae04f21518b0753de77cb1810e536019290e6b5746bffe4b1c79b3c5bdae6` |
| optimized | 16537997732 | 275823 | `a58d8a7fa275bd8e4b2c39f7753d890305517a72a150a0fdd2a9b0eae327f94e` |

Both profiles execute 18 exact tests per arm: parent 5 specified-marker failures
and 13 controls passed; candidate 18 passed. Candidate regression has 86 passed,
0 failed and 0 ignored: 69 `cluster::` names plus 17 `search_cluster::` names
selected by libtest's substring filter. Both profiles actually compile both
arms with `fresh=false` and independent targets. Optimized means O3, LTO off,
CGU 128, debug assertions/overflow checks off. No performance claim is made.

Each ZIP has 214 members and 213 size/SHA inventory entries covering every
member except the inventory itself. CRC and all inventory entries passed.
The optimized ZIP was downloaded as a complete original archive through the
GitHub artifact tool and its returned download URL, directly to the filesystem.
The model did not transport or reconstruct its binary contents.

`optimized-48812436412-jobs.json` records job 150079105960 and evidence
publication job 150086766007 as completed/success. The decoded optimized job
log was transferred directly as UTF-8; its exact saved size/SHA is in
`optimized-48812436412-job.receipt.json`.

## Replaying the audit

`audit_promotion_archive.py` only reads the existing ZIP, original metadata and
local Git objects. It does not execute tests, compile products, extract a ZIP,
or intentionally fetch missing Git objects. A replay verifies observations;
the original runner remains the source of the experimental executions.

From this directory, use a local checkout containing the frozen commits and
the original corrected study script:

```sh
python3 audit_promotion_archive.py \
  --archive optimized-48812436412.zip \
  --metadata optimized-48812436412-artifact.json \
  --repository /workspace/scratch/a19b17ee0d24/cluster-promotion \
  --runner-source /workspace/scratch/a19b17ee0d24/cluster-promotion/tools/research/pr158_session_f_cluster_promotion/run_gate.py \
  --parent 90e8903944216a7baa6a19cdaa44ac0c41026c92 \
  --candidate c1d5c02e95384f30f037295e9aad9ecb622ce59b \
  --mode optimized --exact-count 18 --parent-counterexamples 5 \
  --regression-count 86 --output optimized-48812436412-audit.json
```

For the debug archive, substitute `debug` for `optimized` in the archive,
metadata, mode and output arguments. The original debug independent receipt is
`debug-48812436412-audit.json`.

## Evidence boundaries and preserved negative result

The auditor independently checks immutable trees, four common-oracle blobs,
the two production file blobs, all 686 paired source-input receipts, actual
Cargo/rustc source/profile/features, exact outputs, and the original runner's
successful 2497-file manifest checks. The original archives exclude ELF
bytes; executable SHA values are runner receipts.

`optimized-48812436412-native-manifest-probe.json` preserves a failed additional
local binding attempt: the partial clone lacks the parent's committed
`source-manifest.json` blob. `GIT_NO_LAZY_FETCH=1` rejected that access. No
source checkout or archive restoration was performed. The base audit retains
the same scope as the original debug audit. `--native-manifests` can require
this additional binding in an already complete clone; missing blobs are an
explicit audit failure in that mode.

These observations predate the separate manual-deadline counterexample and
successor fix. Acceptance of that successor and of A's neutral-runtime
adaptation requires their own frozen source and gate evidence.
