# Interrupted campaign: byte-exact compact preservation

The compact deliverable is `runs.hist.jsonl.xz`, `prefix-receipt.json`,
`damaged-provenance.json.xz`, and `RECONSTRUCTION_CHECK.json`. Keep these together
with the repository's `scripts/pack_results.py`. `prefix.canonical.jsonl.gz` is a
temporary derived file and need not be copied into the final repository archive.

All 164 complete records, IDs `000` through `163`, are retained without selection:
99,346,417 exact JSONL bytes, 328 histograms, and 9,309,664 exact histogram bins.
The packed prefix is 6,400,020 bytes. Every complete record's original stdout
SHA was independently checked while decoding the damaged source and again while
restoring the packed prefix. The supplied recovered prefix and fragment were
compared byte-for-byte with an independent zlib decode of the frozen damaged file.

The source gzip did not reach EOF. Its trailing 5,867 decoded bytes are damaged
text, not a JSON object, and contain no complete stdout field. Job `164` remains
**attempted, result unavailable, engine status unknown**. It must not be relabeled
successful, failed at the engine, or unattempted. This recovery ran no benchmark
and did not rerun any attempted job.

The original measurements did not hold the later-established common timing lock.
Their classification remains **nonexclusive observational; adoption ineligible**.
Recovery under the common lock does not upgrade that provenance. All CPU-heavy
recovery, compression, and reconstruction checks were run under
`/tmp/nazo-state-round5-timing.lock`, pinned to CPU 0.

## Restore the valid complete-record prefix

Use the repository script with a new output path; do not overwrite original files:

```sh
flock /tmp/nazo-state-round5-timing.lock taskset -c 0 python3 \
  research/33-full-engine-round8/scripts/pack_results.py restore \
  /path/to/runs.hist.jsonl.xz /tmp/p8-prefix-restored.jsonl.gz \
  --receipt /path/to/prefix-receipt.json
```

This recreates the canonical, single-member, complete-prefix gzip with SHA-256
`b9b2146ef9f96ff82e08ba08773df973743f47adaf92b85eedf7353405587d35`.
Use a `.jsonl` destination instead to recover the exact raw records with SHA-256
`4f59b3b570e8073cce6fc273b70f58007b71e5f409fe5768bfe44ccf4721c1dc`.

The canonical gzip is explicitly a derived complete-prefix view; it is not a
replacement falsely labeled as the original damaged archive. Exact gzip
reproduction was verified with Python 3.12.14 / zlib 1.3.2, recorded in the
provenance capsule. Raw JSONL preservation is independent of gzip implementation;
exact compressed-byte reconstruction requires the recorded gzip behavior and
fails its SHA check if a different implementation produces different bytes.

## Reconstruct the original damaged gzip, including corruption

The first **25,545,103 bytes** of the canonical prefix gzip equal the original
damaged gzip. Appending the capsule's **1,649 original suffix bytes** reconstructs
all **25,546,752 original bytes**, with original SHA-256
`c8a0f576e8ac27c9143f1e7c23b7ced048ee99a96e6b95ac53f1c7b04b535157`.

The capsule is ordinary XZ-compressed JSON. After restoring the canonical prefix,
the following reconstruction can be run on CPU 0 under the same common lock:

```python
import base64, hashlib, json, lzma
from pathlib import Path

capsule = json.loads(lzma.decompress(Path('/path/to/damaged-provenance.json.xz').read_bytes()))
prefix = Path('/tmp/p8-prefix-restored.jsonl.gz')
target = Path('/tmp/p8-interrupted-reconstructed.gz')
digest = hashlib.sha256()
with prefix.open('rb') as source, target.open('xb') as output:
    remaining = capsule['copy_prefix_bytes']
    while remaining:
        chunk = source.read(min(1 << 20, remaining))
        if not chunk:
            raise ValueError('short restored prefix')
        output.write(chunk)
        digest.update(chunk)
        remaining -= len(chunk)
    suffix = base64.b64decode(capsule['suffix_base64'], validate=True)
    output.write(suffix)
    digest.update(suffix)
if digest.hexdigest() != capsule['original_archive_sha256']:
    raise ValueError('damaged archive reconstruction SHA mismatch')
if target.stat().st_size != capsule['original_archive_bytes']:
    raise ValueError('damaged archive reconstruction size mismatch')
```

This procedure was actually checked using a prefix regenerated **from the saved
packed artifact**, not merely the first temporary gzip. Every reconstructed byte
was compared against the frozen original copy, and the original SHA and length
matched. The formal check is `RECONSTRUCTION_CHECK.json`.

The capsule also retains the complete raw fragment and complete original
`campaign-progress.log` as base64 fields, each with its own SHA. The fragment SHA
is `ebdb08244d0eeaac442c8c3b97c2d546b9c67ed58a481a962a9266e9e761a94a`.
Decode `raw_fragment_base64` or `original_progress_log_base64` into a new file and
check the corresponding hash to recover the exact incident evidence. Do not
discard those fields or replace the original ENOSPC incident with a budget-stop
or successful-campaign narrative.
