# Lossless transport of the original owner-study archive

The original Actions archive remains exactly **14,061,864 bytes**, with SHA-256
`3b9050a096421501f65cc29e448d0f0e95f8e3d5c309b8693d822118edfd8088`.
It is stored as two ordered, uncompressed byte fragments so that each Git blob
fits the MCP request size limit. No archive member or experimental observation
is removed, recompressed, rewritten, or replaced.

The attempted single-blob publication failed with HTTP 400 because a 16 MiB
MCP request cannot contain the archive's 18,749,152 base64 bytes plus JSON
overhead. This is a transport limit, not a failed product test or a safety
approval rejection. The attempted write does not establish successful upload.

| Fragment, in concatenation order | Bytes | SHA-256 |
| --- | ---: | --- |
| `original-run.zip.part01` | 8,388,608 | `c8db00c88a5ccb3d7a3a0004bf6236717a95a9a770ca977c1c26c03a47bea24a` |
| `original-run.zip.part02` | 5,673,256 | `66adcc600d90839aec7ca8f13d11eeaaf9b94821a7b2b42f6bdc5cb4064e6995` |

## Reassemble and verify

From the repository root, write the reconstructed file outside the checkout.
This avoids introducing an untracked archive into the frozen source manifest.

```sh
owner_archive_restore=$(mktemp -d)
cat research/pr158-session-a/owner-study-aa-20261211/original-run.zip.part01 \
    research/pr158-session-a/owner-study-aa-20261211/original-run.zip.part02 \
    > "$owner_archive_restore/original-run.zip"
printf '%s  %s\n' \
    3b9050a096421501f65cc29e448d0f0e95f8e3d5c309b8693d822118edfd8088 \
    "$owner_archive_restore/original-run.zip" | sha256sum --check
unzip "$owner_archive_restore/original-run.zip" -d "$owner_archive_restore/artifact"
python3 research/pr158-session-a/owner-study-aa-20261211/audit.py \
    "$owner_archive_restore/artifact"
```

All references to `original-run.zip` in the unchanged original `receipt.json`
and `REVIEW.md` mean this reconstructed original archive. Their original byte
counts, SHA-256, Actions identities, member counts, results and verification
claims remain unchanged. `transport-receipt.json` records the fragment mapping
separately. Before this transport commit, concatenation was checked byte for byte
against the original archive and against its SHA-256. No product or performance
test was rerun for this packaging change.

## Preserved history and reviewed content

The pre-transport local branch `work/pr158-a-owner-followup-20261211` continues
to retain this original history:

- Preregistered follow-up: `63f14da6f94813c6df166c7eaff2d853e179c389`.
- Original archive and independent review: `572a0924be0ae98eb5b13f064f3fde0be3e221c1`.
- Reviewed final runner: `51e771affc5237677b524d26bb744c51faca6819`,
  tree `cb8ac46b49054f8fcec1578cb0c93df04607e2b5`.

The publishable transport commit uses `63f14da6` as its sole parent and takes
its final reviewed contents from `51e771af`. Its only content differences from
that final tree are the two fragments replacing the ZIP, this transport note,
the separate transport receipt, and the regenerated source manifest. It does
not make `572a0924` or `51e771af` ancestors of the publishable branch, so publishing
the new history does not require uploading their oversized archive blob.

Frozen product SHAs, experiment plans, thresholds, schedules, profile, original
study/runner/driver, follow-up tests and all previous positive and negative
evidence remain identical to the reviewed final tree. The new transport commit
does not claim that the follow-up has run or that performance is accepted.
