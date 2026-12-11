# Session A corrected study independent review

Run: 48771842284; job: 149937687121; infrastructure SHA: 3224ce98bc213eb5fdb6e18392f9472b79a21f97.
Actual result: inconclusive-aa. 96 observations collected; no owner A/B or clock build/measurement ran.
Artifact 16518895229: 14,061,864 bytes; SHA-256 3b9050a096421501f65cc29e448d0f0e95f8e3d5c309b8693d822118edfd8088.
1492 members; 1491 indexed member hashes verified. 168 original histograms and all 96 pooled P99 values independently checked. No audit mismatches.

## Completed build and recovery evidence

All three exact clean sources built under full-o3-off-cgu128. Full core and service feature sets, actual O3/CGU128/LTO-off compiler commands, real compiler identity and common measured path were checked. Native and wire drivers are byte-identical across the three arms; service and commands drivers differ. Each arm passed the identical 48-case real recovery oracle (144 executions of 48 unique combinations).

| Arm | Cargo seconds | Server ELF bytes | Server .text bytes | Commands ELF bytes | Commands .text bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| parent | 315.262 | 75769280 | 31740885 | 68098848 | 24079909 |
| neutral | 232.877 | 75736640 | 31739237 | 68080208 | 24080197 |
| view | 191.830 | 71830376 | 31768533 | 63917040 | 24086645 |

Compile elapsed times include dependency reuse and are not controlled performance comparisons. Smaller overall ELF does not imply smaller .text: view server .text grew 29,296 bytes versus neutral; commands .text grew 6,448 bytes.

## AA results

Every paired-median metric stayed within the registered center limits. No cell failed CPU or RSS/PSS thresholds, and every client had at least 1,000 batches. Three cells failed individual-pair bounds; one failed the one-second target because all eight runs hit the declared WAL batch cap.

| Cell | Decision | Throughput paired median | P99 paired median | CPU paired median |
| --- | --- | ---: | ---: | ---: |
| c01-commands-memory-v32 | pass | 1.006459 | 0.996684 | 0.993587 |
| c02-commands-write-v32 | pass | 1.006522 | 1.001206 | 0.993519 |
| c03-commands-sync-v32 | reject | 1.013586 | 1.036817 | 1.059352 |
| c04-request-memory-v32 | pass | 1.004881 | 0.998036 | 0.995070 |
| c05-request-write-v4096 | reject | 1.006357 | 0.999434 | 0.993680 |
| c06-request-sync-v65536 | reject | 1.048542 | 0.918017 | 0.996468 |
| c07-tcp-memory-v32 | pass | 0.999439 | 1.000822 | 1.001647 |
| c08-tcp-write-v4096 | pass | 1.001506 | 0.990006 | 0.998474 |
| c09-tcp-sync-v32 | pass | 1.007489 | 1.092617 | 0.978954 |
| c10-tcp4-memory-v32 | reject | 0.997147 | 1.005666 | 0.995600 |
| c11-tcp4-write-v65536 | pass | 1.001359 | 0.999106 | 0.998578 |
| c12-tcp4-sync-v32 | pass | 0.983028 | 1.038572 | 1.011820 |

- c03 commands Sync 32 B: block 0 throughput B/A = 1.217347 (>1.20); P99 = 0.379731 (<0.65), 2435.071 -> 924.671 us.
- c05 request Write 4096 B: all eight runs reached 30,771-batch cap, 0.939770222..0.961727478 s. WAL = 1,017,316,592 bytes each. Sample floors and replies/final/reopen passed; duration did not.
- c06 request Sync 65536 B: block 0 throughput B/A = 1.304255 (>1.20); P99 = 0.543397 (<0.65), 554.495 -> 301.311 us.
- c10 TCP4 Memory 32 B: block 2 P99 B/A = 2.296996 (>1.35), 56.031 -> 128.703 us. Throughput ratio 0.908698 and CPU ratio 0.934081 remain within their AA bounds.

All 96 observations verified replies/final state; all 64 persistent observations also reopened. These checks are healthy-OS process/normal-exit recovery evidence, not power-loss proof.

## Follow-up boundaries

Preserve this failed AA result. The concrete controllable issue is the c05 WAL cap: a separately preregistered follow-up can increase that cell budget while retaining the time/sample floors. The three outlier pairs are actual same-ELF variability; their causes have not been identified, and neither first pairs nor tail outliers may be dropped retroactively. No new run or threshold change was performed by this review.

## Artifact scope

17,896,250 bytes uncompressed. Symbols occupy 12,504,534 bytes (12,467,957 ZIP-compressed), mostly nine compressed nm text files. Measurements: 1,175 members / 2,655,222 bytes. Commands: 267 / 1,189,777 bytes. Builds: nine / 1,163,309 bytes. No ELF/rlib magic, source checkout, repeated research snapshot, or storage payload is present. The exact original 14 MB ZIP plus a small identity/review index is a simple lossless retained record; committing extracted duplicates is unnecessary. Removing symbol texts and keeping hashes alone would not be lossless.

## Retained evidence and read-only reproduction

This directory keeps one exact original ZIP. No extracted artifact directory is
committed. `receipt.json` records its identity and the independent verification;
`audit.json.gz` retains the complete independent review output, and
`raw-review.json.gz` retains the histogram/archive-size cross-check. These derived
review files do not replace or alter any original observation.

To reproduce the independent review, extract `original-run.zip` into an empty
scratch directory, then run `python3 audit.py /absolute/path/to/extracted-artifact`.
The script checks the original file inventory, feature/compiler/source contracts,
recovery combinations, paired ratios, unchanged AA decisions, absence of rejected
A/B phases, every retained histogram, pooled P99 and compact raw-file hashes. It
reads evidence only; it does not invoke Cargo, a service or a performance driver.
