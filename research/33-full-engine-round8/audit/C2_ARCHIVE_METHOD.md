# Complete C2 compact archive

`archive_c2.py` prepares a lossless archive of the **completed, independently
audited** normal C2 panel. Preparation and its synthetic self-test read no live
performance data. Actual packing must wait for the complete 144-process receipt
and a passed `audit_locked_c2.py` result.

The large data is stored once: `runs.hist.jsonl.xz` preserves every original raw
canonical JSONL record, including the original stdout bytes, floats, errors and
all exact histogram bins. It uses the already reviewed histogram-varint codec;
unrecognized text stays literal. No quantile approximation, adverse-result
selection or sample removal occurs.

`metadata.json.xz` retains exact original bytes of the manifest, final receipt,
attempt ledger and summary CSV. It also preserves the passed independent audit,
all 22 admitted source/configuration/PLAN inputs, the existing-ELF build binding,
three referenced historical build/commit receipts, the independent build-binding
review and the reviewed runner/audit/archive source files. Those evidence files
restore under `evidence/repo/` with their original repository-relative paths.
Historical absolute build and command paths are retained as evidence, not
rewritten to pretend that a relocated archive was the original execution.

The compressed package consists of:

- `runs.hist.jsonl.xz`: lossless complete canonical record stream.
- `metadata.json.xz`: exact small files and frozen source/build/audit evidence.
- `archive-receipt.json`: all member sizes/hashes, each original record's gzip
  header and raw SHA, codec identity and verified compressor runtime.
- `ROUNDTRIP_CHECK.json`: produced only after actual complete restoration and
  comparison against the source files.

## Reconstructing both original gzip representations

The canonical archive and each `records/NNN.json.gz` contain the same raw record
bytes, so their compressed duplicates need not all be retained in Git. Restore
decodes each exact raw line once, recreates the corresponding per-job gzip using
level 9 / mtime 0, and also writes the canonical gzip using FNAME `runs.jsonl`,
level 9 / mtime 0 and a flush after each original line.

The original ten-byte per-job gzip header is preserved. This handles the known
Python/platform difference in the gzip OS byte without claiming that a different
DEFLATE stream is identical. Every reconstructed per-job compressed SHA must
equal the original attempt ledger, and the entire canonical gzip must match its
original receipt SHA. Any incompatible compressor fails those checks. The exact
raw JSONL and source-file bytes remain recoverable with the standalone codec
even if a future gzip implementation cannot reproduce the original compression.

Packing holds `/tmp/nazo-state-round5-timing.lock` and runs on CPU 0. It verifies
canonical/per-job/ledger correspondence, creates the compact package, restores
all campaign files into a temporary directory under `/tmp`, and compares every
original and restored file hash. Temporary large files are removed afterward.
The original campaign directory is never modified or deleted. The only omitted
nonmeasurement file is a leftover emergency-reserve allocation, if present.
An unexpected unindexed campaign artifact causes rejection rather than silent
omission; keep derived analysis reports outside the original campaign directory.

The compiled ELF and compiler/dependency caches are not duplicated inside this
results package. The original ELF identity, build inputs and receipts are
preserved. Retain the exact ELF separately when a later source/ELF audit is
required; its verifier accepts an explicitly relocated copy with the same SHA.

## Commands

The preparation check uses three tiny synthetic records and no campaign inputs:

```sh
taskset -c 0 python3 research/33-full-engine-round8/audit/archive_c2.py self-test
```

After complete independent audit, create a new compact directory. The tool owns
the common lock; do not wrap it in a second `flock` on the same pathname.

```sh
python3 research/33-full-engine-round8/audit/archive_c2.py pack \
  --source /tmp/nazo-p8-c2-9a14c82de1a3 \
  --audit /path/to/passed-independent-c2-audit.json \
  --out /path/to/new-compact-c2
```

Restore into a new directory outside the Git repository:

```sh
python3 research/33-full-engine-round8/audit/archive_c2.py restore \
  --archive /path/to/compact-c2 \
  --out /tmp/new-restored-c2
```

The restoration produces all original canonical and per-job gzip files, all
original small files, the evidence snapshot and `RESTORE_CHECK.json`. To repeat
the full numerical/source/ELF audit using the preserved evidence tree:

```sh
flock /tmp/nazo-state-round5-timing.lock taskset -c 0 python3 \
  /tmp/new-restored-c2/evidence/repo/research/33-full-engine-round8/audit/audit_locked_c2.py \
  --root /tmp/new-restored-c2/evidence/repo \
  --campaign /tmp/new-restored-c2 \
  --binary /path/to/exact-retained-c2-ELF \
  --output /tmp/new-independent-restored-c2-audit.json
```

The script's default plan and build-binding paths resolve within the restored
evidence tree. No benchmark is executed by either archive operation or auditor.
