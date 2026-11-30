# P9 compact lossless evidence package

This package preserves **1,134 original evidence files**
(20,090,816 bytes) in a deterministic normalized tar.xz archive
of **11,667,172 bytes**, split into **60 chunks**.
Every chunk is at most 192 KiB. No ELF binary is included.

| Evidence prefix | Files |
|---|---:|
| `results/formal` | 990 |
| `validation/admission` | 12 |
| `results/profiles` | 37 |
| `results/phases` | 57 |
| `results/processed/summary.json` | 1 |
| `audit/elf` | 35 |
| `audit/PREFIX_NUMERIC_REVIEW.json` | 1 |
| `audit/FINAL_NUMERIC_REVIEW.json` | 1 |

The package was created only after all 330 fixed formal receipts were complete.
Original files were left untouched. Small plans, analyses, scripts and review
reports may also remain directly browsable outside this package; their duplication
does not represent extra measurements. `results/processed/summary.json` and
textual disassembly under `audit/elf`, plus the prefix/final numeric review JSON,
are included; the review Markdown and human summary tables remain directly browsable.

## Verify and restore

From the repository root, choose a destination that does not already exist:

```bash
python3 research/33-coordination-round9/scripts/archive_evidence.py restore \
  --package research/33-coordination-round9/evidence \
  --destination /tmp/nazo-p9-evidence-restored
```

The restored directory contains `results/formal`, `validation/admission`,
`results/profiles`, `results/phases`, `results/processed/summary.json` and `audit/elf`,
plus `audit/PREFIX_NUMERIC_REVIEW.json` and `audit/FINAL_NUMERIC_REVIEW.json`,
with exactly their original file bytes.
To compare every restored file byte-for-byte against an expanded source tree:

```bash
python3 research/33-coordination-round9/scripts/archive_evidence.py restore \
  --package research/33-coordination-round9/evidence \
  --destination /tmp/nazo-p9-evidence-compared \
  --against research/33-coordination-round9
```

`MANIFEST.json` binds the full archive, each chunk, and each `members-*.json`
manifest. Those member manifests bind every original relative path, byte length
and SHA-256. The restore command validates each level, rejects unsafe paths and
nonregular entries, and refuses to overwrite an existing destination.

Whole archive SHA-256:
`536831b7f419bd330d2b7d0cf1d90aeae75ecca044111c07330948dba0bab14f`.

`VERIFY.json` records the actual local reconstruction, extraction, every-member
hash verification and byte comparisons against all originals. This was performed
under the same public timing flock, with CPU 0 affinity, after packaging. It is
not just a dry-run or a list of hashes. The temporary validation extraction was
removed after successful comparison. Restore runs no benchmarks or tests.

The tar stream uses lexical member order, uid/gid 0, empty owner names, mode 0644
and mtime 0; XZ uses preset 6 and CRC64. Payload bytes, including existing gzip
files, remain exact. Original filesystem permissions/timestamps are intentionally
not reconstructed because this is a data-evidence package. Runtime versions are
recorded in the manifest. No plan, runner, measured source or frozen ELF was edited.
