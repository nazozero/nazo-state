# Independent static review of diagnostic archiving

Reviewer: the Kevy/source and C1 evidence reviewer, not the author of this archiver or either diagnostic numeric auditor. Scope: source inspection on CPU 0; no benchmark, formal archive read, compression, or numeric audit was executed for this review.

## Reviewed identities

| File | SHA-256 |
|---|---|
| `scripts/archive_diagnostic.py` — initial version | `4e1124876a51c8d656660477375e1f4ac01f4ebd536e74494ebd8cd4598edc7b` |
| `audit/audit_original_phases.py` | `800142cc1dcf00f8edd5757429c6ace05a895f3eb3ddfe2b51536c359b1650f7` |
| `audit/audit_scheduler_diagnostic.py` | `ce231c051af0a0c41286f58dae09b8223cdde57eae6b53d11ddfa7cd2dc98094` |
| `scripts/run_locked_plan.py` | `a197177e30dd2880bc4617400a93df91f2b94d50f9290aef14c6e942d8bbf7aa` |

**Initial result: changes required before claiming that all archived files are the previously audited evidence.** Findings were sent to the author before any change to the archiver. The reviewer did not edit that script.

## What is already correct

The archiver requires a complete diagnostic receipt with no failures, 16 or 34 completed processes, and an independent `passed` audit. It binds the audit to the current campaign receipt, canonical compressed archive, ledger and CSV. Both actual auditors emit the fields used for those checks (`campaign_receipt_sha256`, `archive_sha256`, `raw_sha256`, `ledger_sha256`, `summary_sha256`). The `passed_with_recorded_unsuccessful_observations` scheduler outcome is deliberately rejected by the exact `passed` gate.

Its ordinary USTAR/XZ archive preserves the original compressed files directly; it does not reserialize records or reproduce gzip compression. Members have explicit regular-file headers and fixed safe relative paths, and extraction uses a fresh temporary directory, validates the complete member list and regular-file type, and uses `filter='data'`. Each restored file is checked for length, SHA-256 and exact bytes against its source. The independent audit is copied unchanged alongside the archive. Actual round-trip success must still come from running this procedure after the fixes; static review is not a round-trip receipt.

## Required corrections

1. **Bind every immutable record to the audited ledger.** The initial code computes a new index for each `records/*.json.gz`, but never compares that current hash to `entry['record_sha256']`. An altered record could therefore be packed, restored identically, and paired with a valid older audit. Compare the indexed digest of every record to the corresponding digest in the already bound ledger. Both auditors explicitly validate this digest against the canonical raw line, so no large numeric re-audit is needed here.

2. **Bind the current manifest's scientific identity to the passed audit.** Add the original plan and build receipt as small inputs. Their raw SHA-256 values must match the audit, campaign receipt and manifest; parsed plan must equal `manifest['plan']`; the source hash dictionary and source commit must agree with the bound build receipt. Check the manifest/receipt/build/audit ELF identity and diagnostic/protocol fields. The 34-process audit also emits `source_sha256` and `runner_sha256`. The 16-process audit instead binds its source through `build_receipt_sha256` and `review_sha256`; it does not emit those two fields directly. Do not require nonexistent fields or silently accept absent bindings. The retained external source/build receipts remain necessary for reproducing the audits; the tar is an exact campaign-file archive, not a bundled ELF or complete standalone build snapshot.

3. **Verify the common lock's pathname still refers to the locked inode.** After acquiring the flock and after compression/round-trip, compare the descriptor's `fstat` `(st_dev, st_ino)` to the path's `stat` identity and retain the result. Otherwise a replaced lock path could cause this heavy operation to run outside the current cooperative lock.

4. **Keep the path and admission checks effective.** Reject output directories inside the source campaign, reject a symlinked `records` parent, and reject optimized Python (`-O`) or use explicit runtime checks instead of removable assertions. The existing leaf-file symlink and traversal checks should remain. These changes prevent the script from changing its own input directory or bypassing completion/admission checks under a different interpreter mode.

The auditors' different count fields are `archived_processes` / `total_completed_operations` for 34 processes, and `planned_processes` / `successful_processes` / `completed_operations` for 16. A shared archiver must compare the appropriate schema to the campaign receipt.

## Provenance limit

Neither existing numeric audit outputs a hash of the original manifest bytes. Comparing the plan/build/source/ELF/protocol fields restores the scientific identity chain without rewriting those audits. The new archive index proves the manifest bytes present **at archiving time**. It cannot retroactively prove that every otherwise unconstrained manifest metadata byte (for example a timestamp) was unchanged since the numeric audit. Retain that distinction rather than inventing an earlier manifest hash.

No conclusions about diagnostic values or normal C2 performance follow from this static archive review.

## Authorized correction and field compatibility

After receiving the findings, the author authorized the reviewer to apply the small correction, keeping both numeric auditors unchanged. The initial archiver is retained byte-for-byte in `diagnostic-archive-review/archive_diagnostic.initial.py`; `diagnostic-archive-review/CORRECTION.patch` is its exact unified diff to the corrected version.

| Corrected artifact | SHA-256 |
|---|---|
| `scripts/archive_diagnostic.py` | `df607f03393f692dcae0f14d753c61deb4fa0591d532ebb3a077b386c641ea58` |
| `diagnostic-archive-review/CORRECTION.patch` | `8668552ab38a61ae7afdf9451501cf4b735d7ef381e6f445fd94c5f7eaa9c99c` |

All four required corrections above are implemented. The small `bind_inputs` function was executed against the **actual completed audit/manifest/receipt/ledger and original plan/build metadata** for each schema on CPU 0. The 34-process case accepted its 15 bound source inputs, and the 16-process case accepted its 11 bound source inputs and unchanged independent source/build review. This check did not open any per-job measurement record or canonical measurement archive, rerun numerical audit logic, run a benchmark, or perform archiving. Syntax parsing and the rejection of optimized Python also passed. The exact scope and hashes are retained in `diagnostic-archive-review/FIELD_COMPATIBILITY_CHECK.json`.

The corrected CLI requires `--plan` and `--build-receipt`; `--root` is optional and defaults to this repository. The inputs are:

| Diagnostic | Plan | Actual bound build receipt |
|---|---|---|
| Original 34 | `DIAGNOSTIC_PLAN.json` | `audit/BUILD_phases.json` |
| Scheduler 16 | `scheduler-diagnostic/PLAN.json` | `scheduler-diagnostic/validation/BUILD_TEST_RECEIPT.json` |

For 16 processes, `scheduler-diagnostic/validation/BUILD.json` is a later explanatory build binding, not the receipt hash referenced by the campaign/auditor, and must not be substituted. The archive output now also retains unchanged copies of the supplied plan and build receipt beside the unchanged audit. Source files remain in the research repository; the ELF is not bundled.

**Corrected static result: field compatibility and the reviewed preservation gates pass.** The author must still review the correction and execute the actual 16- and 34-process archive/extract/byte comparisons. Those resulting `ROUNDTRIP_CHECK.json` files, not this review or the metadata-only check, establish actual complete byte preservation.

### Subsequent actual round-trips

The author reviewed the correction and then executed both archives with the unchanged corrected script. The semantic reviewer subsequently read the small resulting receipts; no archive or numeric audit was repeated by the reviewer.

| Panel | Original files compared | Actual receipt | Receipt SHA-256 |
|---|---:|---|---|
| Original callback 34 | 39 | `results/phases-archive/ROUNDTRIP_CHECK.json` | `210f7876fe1fd59a7e892246dcd6c28dd67594e7cc8a20f53bcefa581044b83e` |
| Scheduler 16 | 21 | `results/scheduler-archive/ROUNDTRIP_CHECK.json` | `dc9f6a855b7271d074a9222e6b7cfa34729c855495f85bf5dd2b026f68044c93` |

Both receipts report `passed`, all restored file bytes identical, protected inputs unchanged, and matching before/after common-lock device 39 / inode 4954. They bind the unchanged corrected archiver SHA above and preserve the manifest metadata limitation. This completes the actual preservation step that was pending at the static review boundary.
