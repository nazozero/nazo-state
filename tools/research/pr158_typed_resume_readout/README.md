# A · typed resume immutable small-record readout

This independent reader starts from public 82051eba77eb096ccb1a20f57544cf03248897b7.
It consumes only bounded ZIP ranges from producer 14271866608cc73d005b53294612c73168ba595d,
run 48990330050 attempt 1, job 150683138287, artifact 16625766046.
The original artifact is 631185664 bytes, named typed-lifecycle-link-resume-48990330050.
Its API digest is frozen in frozen.json. The failed connector download is not
retried; this is a distinct read-only HTTP Range path on an Actions runner.

## Scope

The reader verifies the exact run, job, artifact identity, attempt, success,
expiration, size and API-provided digest before requesting the ZIP redirect.
It consumes no redirect response body and never forwards the GitHub token to
storage. The signed storage URL stays in memory. Redirects on storage requests
are refused. Each request must return HTTP 206, exact Content-Range, exact
Content-Length and identity encoding before any body is read. There are no
automatic retries or full-body fallback.

The EOCD tail request is at most 65557 bytes. The central directory cap is 2 MiB.
Selected entries are capped at 256, each at 4 MiB compressed and expanded,
with 32 MiB total expanded data. All Range requests share a 16 MiB requested-body
budget and metadata plus Range transport is capped at 18 MiB.
Metadata responses are separately capped at 512 KiB. The reader has a ten-minute
soft deadline, a thirty-second request timeout, and a fifteen-minute job budget.

The allowlist reads build JSON records and named metadata/compiler/cache/shard
stdout files, top-level ordinary control records, and existing AA/AB summary.json
and paired.csv. It excludes per-window cell records, JSONL, ELF/rlib/rmeta/so
bodies, the old P artifact, and the console log. No original performance
statistic is recomputed. The producer, its failed history, and all production
and original controller files remain unchanged.

ZIP parsing checks one-disk EOCD/ZIP64 layout, directory bounds, duplicate names
and offsets, traversal, links/special files, compression flags, local/central
header agreement, selected-record bounds, expanded sizes, and CRC32. Each
selected original member is saved byte-for-byte with a new SHA256 receipt.
Central-directory and ZIP-end metadata are preserved. Incidental unselected
bytes in the EOCD tail are not retained.

The API digest is an immutable locator assertion, not a checksum of transferred
ZIP bytes. whole_archive_body_sha256_verified stays false. Partial reads cannot
prove that every unselected member or the complete ZIP body matches that digest.
CRC/member SHA and exact transport ranges provide the narrower stated evidence.

On failure, the new receipt, safe metadata, range records, parsed selection and
already verified original members remain. The reader does not retry, change its
selection, relax a cap or run a product. Extraction success is not source
correctness, performance acceptance, or authority to enable D12.

## Local controls and next action

test_readout.py uses synthetic in-memory ZIP files and HTTP headers:
original-byte extraction, exclusion, traversal/duplicates/symlinks, CRC/local-name
failures, size limits, HTTP 200/wrong-range refusal, ZIP64 local sizes, malformed
EOCD and pre-request transfer budgets. It opens no network connection.

Only the readout branch and its helper/workflow paths trigger the new job.
Ordinary ci.yml excludes this helper branch. The new artifact contains only
the bounded readout directory. Root reviews the local commit before publication;
no readout or product has run during preparation.

Preparation controls: 7/7 passed in 0.007 seconds. Local receipt: /workspace/scratch/c381dc448f24/typed-resume-readout-controls-r1.log; SHA256 c23b9b0e85427535b31f720b3ceae4e8dea8885480a2c26882b4d9cdd38240a5. No remote metadata, storage URL or artifact body was requested during preparation.
