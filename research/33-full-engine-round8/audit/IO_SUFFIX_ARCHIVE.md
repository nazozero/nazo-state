# Lossless IO-suffix archive and restoration

`archive_io_suffix.py` preserves the original IO-recovery suffix after its final
receipt exists. It is an artifact tool, not a benchmark runner. It refuses live
or incomplete output, never changes the original directory and never executes
an engine. All heavy packing, restoration and validation holds the common
timing flock and uses the coordinator CPU. The frozen IO controller and its
imported audit helper remain untouched.

## Compact artifacts

After the suffix finishes:

```sh
python3 research/33-full-engine-round8/audit/archive_io_suffix.py pack
```

Defaults:

- Source: `/tmp/nazo-p8-io-suffix-9a14c82de1a3`.
- Output: `/tmp/nazo-p8-io-suffix-packed-9a14c82de1a3`.

The verified compact output can then be copied as one directory into the
repository, for example `research/33-full-engine-round8/results/io-suffix-archive`.
The format uses relative member names, so moving that packed directory does not
alter artifact identities. Large temporary raw records are created only under
`/tmp` and are removed after the tool's own verification.

The packed directory contains:

| File | Content |
|---|---|
| `records.hist.jsonl.xz` | Exact concatenation of the 117 original raw JSONL record lines, packed by the existing `scripts/pack_results.py` fragment/histogram-varint codec. This is not plain JSONL inside XZ. |
| `metadata.json.xz` | Exact original bytes, encoded in a small capsule, for top-level manifest/checkpoint/receipt, each job's attempt-start/result/lock-release JSON, and the interrupted original campaign manifest. No JSON reformatting is used for retained originals. |
| `canonical-stream-receipt.json` | Hashes and coverage of the derived canonical stream. It is not a replacement execution receipt. |
| `archive-receipt.json` | Every original evidence file's size and SHA, gzip reconstruction recipes, compressed artifact identities and protocol provenance. |
| `ROUNDTRIP_CHECK.json` | Successful reconstruction proof comparing every restored evidence file against its actual original. |

The archive retains all **705 suffix evidence files**: 3 top-level files and 6
files for each of the 117 original job folders. It also retains the original
interrupted campaign's manifest as `evidence/original-campaign-manifest.json`,
for **706 files** in the complete restoration check. That manifest was not in
the separately compacted damaged-byte provenance capsule. The archive does not
retain the 64 MiB emergency
space-reservation file, whose contents are not measurement evidence. The
original file is not deleted by the archiver.

## Exact per-job reconstruction

The frozen `save_record` writes:

```python
raw = (json.dumps(record, separators=(',', ':')) + '\n').encode()
compressed = gzip.compress(raw, compresslevel=1, mtime=0)
```

The archiver keeps the original raw line itself; it does not regenerate that
line from a parsed JSON object. It first proves that the known compression
recipe reproduces every original `record.json.gz` byte. The original ten-byte
gzip header is retained separately so later Python/platform changes to the OS
header byte do not cause a false content mismatch.

`stdout.txt` and `stderr.txt` are reconstructed from the original record's exact
string values. Before packing, the tool compares these encoded bytes with the
actual stream files and their original checkpoint hashes. Any mismatch causes
refusal, not silent omission. The three small per-job receipt files and three
top-level files are restored from their original bytes in the metadata capsule.

Every reconstructed file must match its original size and SHA before the tool
reports success. After packing, the tool automatically restores a temporary
directory, compares all 706 files directly against their original files and
writes the round-trip proof. No original job record is replaced or selected by
its performance.

## Compressor-version boundary

The observed runtime for the frozen controller is Python 3.12.14 with zlib
1.3.2; the expected gzip header is `1f8b0800000000000403`. The archive records the
actual archival runtime and every original per-record header. Raw JSONL and
stream-text identities do not depend on recompressing with that runtime.

Exact `record.json.gz` reconstruction additionally requires a compatible
DEFLATE implementation. A newer zlib may produce different compressed bytes for
the same raw data. Restoration always checks the original compressed SHA and
fails explicitly if this happens; it never calls the result bit-identical
merely because decompression matches. Use a compatible original Python/zlib
runtime in that case. No new native library or compression dependency is
introduced. This is the same explicit compressed-byte compatibility boundary
as the existing canonical gzip/prefix restoration.

## Restore anywhere outside the repository

The destination must be new, and large restored folders must remain outside
the git checkout:

```sh
python3 research/33-full-engine-round8/audit/archive_io_suffix.py restore \
  --archive research/33-full-engine-round8/results/io-suffix-archive \
  --out /tmp/nazo-p8-io-suffix-restored
```

This restores the original top-level manifest/checkpoint/receipt and all 117
job folders, and adds `RESTORE_CHECK.json`. Original metadata, including
absolute historical evidence paths, remains byte-identical. It is not rewritten
to make paths appear local to the restored directory.

## Re-run the independent gap audit

With the original prefix evidence still at its original paths, pass the
restored suffix directory and a fresh audit output directory:

```sh
python3 research/33-full-engine-round8/audit/audit_io_recovery.py \
  --suffix /tmp/nazo-p8-io-suffix-restored \
  --out /tmp/nazo-p8-io-restored-audit
```

If the prefix and incident evidence were also moved, reconstruct their original
bytes from the separately retained prefix/provenance artifacts, then provide
the explicit path overrides without altering the retained manifest:

```sh
python3 research/33-full-engine-round8/audit/audit_io_recovery.py \
  --suffix /tmp/nazo-p8-io-suffix-restored \
  --prefix /tmp/nazo-prefix-restored/valid-prefix.jsonl \
  --interrupted-archive /tmp/nazo-prefix-restored/interrupted.gz \
  --partial-record /tmp/nazo-prefix-restored/partial-record.bin \
  --progress-log /tmp/nazo-prefix-restored/campaign-progress.log \
  --original-manifest /tmp/nazo-p8-io-suffix-restored/evidence/original-campaign-manifest.json \
  --out /tmp/nazo-p8-io-restored-audit
```

Each override must match the original bound bytes and SHA. The auditor also
needs the original source/build receipt and the original ELF, or its identical
relocated bytes supplied with `--binary`. Restoring artifact files does not
rebuild or rerun the benchmark.

The standard prefix raw restore uses the existing codec, for example:

```sh
python3 research/33-full-engine-round8/scripts/pack_results.py restore \
  /path/to/recovered-prefix/runs.hist.jsonl.xz \
  /tmp/nazo-prefix-restored/valid-prefix.jsonl \
  --receipt /path/to/recovered-prefix/prefix-receipt.json
```

The prefix package's `RESTORE.md` gives the full damaged-archive reconstruction:
restore the canonical gzip, keep its first 25,545,103 bytes and append the exact
1,649-byte suffix from `damaged-provenance.json.xz`. That capsule also retains
the original 5,867-byte fragment and progress log. Its reconstruction check
requires the interrupted gzip SHA to remain
`c8a0f576e8ac27c9143f1e7c23b7ced048ee99a96e6b95ac53f1c7b04b535157`.

The archive preserves the explicit result gap at 164, the original prefix's
nonexclusive status and the suffix's later common-lock protocol. Its verified
suffix completeness does not become a complete 282-result campaign, and it
does not permit pooling the two segments into an adoption statistic.
