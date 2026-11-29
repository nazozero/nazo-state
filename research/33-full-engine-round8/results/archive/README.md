# Lossless research result archive

`../../scripts/pack_results.py` is a research-only storage tool. It does not change the engine, harness, runner, build receipts, metrics, or the set of retained runs. Do not pack an archive while the runner is writing it. A finalized runner receipt is required by `pack`; a receipt with failed runs is allowed, and every recorded failure is retained.

## This campaign stopped on I/O, not its time budget

The original round-eight campaign has no final successful receipt. Its complete
records are preserved in `../original-prefix/`; follow that directory's
`RESTORE.md` for the verified byte-exact reconstruction. Task 164 remains
attempted with unavailable output and must not be rerun. The separate locked
suffix has its own receipt and archive recipe in
`../../audit/IO_SUFFIX_ARCHIVE.md`. The generic budget-continuation recipe below
is not the recovery procedure for this incident.

## Use after a normally finalized campaign

Run from the repository root. The destination must not already exist.

```sh
python3 research/33-full-engine-round8/scripts/pack_results.py pack \
  research/33-full-engine-round8/results/campaign/runs.jsonl.gz \
  research/33-full-engine-round8/results/archive/runs.hist.jsonl.xz \
  --receipt research/33-full-engine-round8/results/campaign/receipt.json

python3 research/33-full-engine-round8/scripts/pack_results.py verify \
  research/33-full-engine-round8/results/archive/runs.hist.jsonl.xz \
  --receipt research/33-full-engine-round8/results/campaign/receipt.json
```

`--preset 0` through `--preset 9` selects the XZ compression preset; the default is 6. `verify` decodes every record and recomputes all integrity checks without writing a restored archive. Neither command deletes the source. Any later removal of a redundant original archive is a separate action after successful restoration and independent audit.

Restore a copy for the existing independent campaign audit:

```sh
python3 research/33-full-engine-round8/scripts/pack_results.py restore \
  research/33-full-engine-round8/results/archive/runs.hist.jsonl.xz \
  research/33-full-engine-round8/results/archive/restored.jsonl.gz \
  --receipt research/33-full-engine-round8/results/campaign/receipt.json
```

A destination ending in `.gz` uses **FNAME `runs.jsonl`, mtime 0, compression level 9, and one flush per original record**, matching the runner even when the output filename is different. It also requires the rebuilt gzip file SHA-256 to match the original `archive_sha256`. Exact gzip bytes depend on the original Python/zlib implementation; a mismatch fails and removes the new output. Restore to a destination ending in `.jsonl` for the exact uncompressed JSONL bytes independently of gzip implementation. Existing destinations are never overwritten.

## Budget continuation and a concatenated gzip union

**Pack and restore each original segment separately.** If a budget stop leaves `campaign/runs.jsonl.gz` and continuation writes a separate `remainder/runs.jsonl.gz`, use one packed archive and its own original receipt for each. A budget-stop receipt with `complete=false` is accepted: its recorded data and adverse outcome remain intact.

The reader can decode a concatenated, multiple-member gzip and preserve its complete raw JSONL, but this format does **not** store gzip member boundaries. Restoring such a union directly to `.gz` produces one member, fails the original compressed-file hash check, and removes that output. Do not use a packed union as the only byte-exact backup of the original gzip segments.

After restoring and hash-checking the two original `.gz` segments, reconstruct the union by binary concatenation in the documented order: **original campaign gzip bytes followed by remainder gzip bytes**. Check its SHA-256 against the union connection proof. Byte-identical inputs in the same order reproduce the byte-identical union; no decompression or recompression is involved in that last step.

Keep the original budget-stop receipt, the suffix receipt and continuation plan/attempt mapping, and the union connection proof alongside the packed segments. The proof must identify ordered segment hashes and the resulting union hash. A complete union receipt must not replace or hide the original budget-stop receipt. This storage tool does not reinterpret the reason for stopping or select which runs belong to the continuation.

## Format and lossless boundary

The outer file is an XZ-compressed JSONL stream with a version header, one fragment array for **every original runner record**, and a footer. In each fragment array, even positions are literal slices of the original record text; odd positions are base64-encoded unsigned varints alternating `ns - previous_ns` and `count`. Each histogram starts with `previous_ns = 0`. The decoder reconstructs `[[ns,count],...]` exactly, then joins the original literal slices.

Only compact histogram arrays with unsigned 64-bit integers and strictly increasing nanosecond bins are encoded. Empty histograms are supported. Unrecognized formatting, unsorted arrays, malformed/partial stdout, and other data stay literal. No metric is rounded, no histogram bucket is merged, and no run, tail sample, negative result, or error text is selected out.

The script deliberately **does not reserialize the original outer runner object or inner stdout object**. It preserves their original floating-point spelling, whitespace, Unicode escaping, string content, key order, and line terminators. The intact original `stdout_sha256` field is checked against the UTF-8 stdout at both pack and restore. The complete restored JSONL byte stream is checked against the original `raw_sha256`. Pack also checks the compressed source `archive_sha256` against the runner receipt; the footer retains both hashes and the receipt hash. Supplying `--receipt` during verify/restore checks the two archive hashes against that external record again.

The footer includes record, encoded histogram, bin, and raw-byte totals. These are archive integrity counts, not a new statistical summary. Gzip and XZ are storage representations of the same original data. The final compressed size must be measured on the completed archive; the tool does not promise a particular size in advance.

## Small synthetic verification

```sh
python3 research/33-full-engine-round8/scripts/pack_results.py self-test
```

This uses temporary synthetic fixtures only: nested/empty histograms, u64 boundary values, floats including noncanonical original spelling, Unicode and escaping, partial failed stdout, and an unsorted histogram that must remain literal. It checks exact JSONL and original single-member gzip bytes, multiple-member raw recovery with rejection of false gzip identity, malformed-varint rejection, raw-hash rejection with failed-output cleanup, and refusal to overwrite an existing archive. It does not inspect or run the formal campaign.
