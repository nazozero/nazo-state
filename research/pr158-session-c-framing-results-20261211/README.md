# Session C framing: complete end-to-end result

The independent framing candidate `63b30d939eba0785aacdc25cd98dbc58a2dced35` remains **HOLD**. It reduces descriptor overhead and improves several array geometries, but the complete TCP experiment also measures repeatable adverse throughput, client CPU and tail latency. Do not integrate the candidate as a general optimization or select a product path by these benchmark widths.

The original [run 48791883188](https://github.com/nazozero/nazo-state/actions/runs/48791883188) completed all planned rows. Its failure conclusion is the retained `completed_diagnostic_aa` outcome. One same-ELF A/A client CPU median failed the original bound; this is not a product crash or missing-row result.

## Evidence and decision

See [the complete 21-case review](audit/framing-review.md) for every ratio, direction count, counterexample and limitation.

- 504 measured windows and 12 functional-only smoke windows; all measured clients exceeded three seconds and 1,000 batches. The actual minimum count was 10,039 batches.
- 873,174 independent raw/count/histogram/CPU/pair/protocol checks and 12,946 independent source/Cargo association checks, no mismatch. Both audit scripts succeeded on their first execution without repair.
- Each product passed 101 network, 45 tracking and 36 normal framing cases. The new framing fixture was independently replayed from its original bytes: 786 commands / 276 exchanges per product. All 48 measured durable reopen observations were retained.
- n340/341 improve throughput by 8.42%/8.85%, server CPU per command by 8.51%/8.78%, and P99 by 6.63%/6.43%, each six of six pairs.
- n511 RESP2 loses 3.86% throughput in all six pairs and worsens P99 in all six. Its client CPU rises 15.76% while total CPU is nearly unchanged. n512 RESP2/3 raises client CPU 21.80%/20.37%, total CPU 3.75%/3.39%, and P99 7.95%/2.95%. Reducing the server's directories is therefore insufficient for full-chain adoption.
- The n4 A/A client CPU median is exactly 0.9301330900599052, outside [0.95, 1.05]. Its A/B remains diagnostic. All original pairs and bounds are retained, without A/A subtraction or rounding a failure into a pass.

The comparison is frozen `3207c15d75d926846fde6d3e368d4de81a4dca3d` to the independent framing candidate, with the full functionality of that source. It is not latest-head or default ThinLTO performance acceptance. Cargo JSON proves matching actual features and O3/debug/assertion profiles. LTO-off/CGU128 are supported by the retained build environment and builder contract, not a verbose rustc invocation. Service/dependency ELF bodies are absent from the source artifact, so the audit does not claim to rehash them independently.

P16 P99 is whole-batch closed-loop latency. Write/Sync cases time reads after setup, not sustained durable writes. RSS/PSS are process endpoint observations, not peaks. Actual syscall counts and per-command direct-path entry are unavailable. These limits apply to both positive and negative conclusions.

## Restore the complete original archive

`artifact-manifest.json` names the original GitHub artifact (16527604309), exact SHA256 and the four sequential parts. Concatenation restores all 12,665,152 original bytes, including every failure and raw record. The 6,434 member records (282,323,816 uncompressed bytes) are in `archive-members.json.xz` with CRC32 and SHA256. No ZIP repacking or text normalization was performed.

```sh
python verify_archive.py --output /tmp/session-c-framing-restored
python audit/framing_independent_recheck.py --archive /tmp/session-c-framing-restored/session-c-framing-48791883188.zip --sha256 3b378fd6c8e623e2ebaabffbdbb878172633d58927af6645b4798a925ed75ca2 --output /tmp/session-c-framing-restored/independent.json
python audit/framing_source_recheck.py --archive /tmp/session-c-framing-restored/session-c-framing-48791883188.zip --output /tmp/session-c-framing-restored/source.json
```

Both auditors use only Python's standard library, read the ZIP without extracting the full tree, and do not execute products, compilers, Git or network operations. The first full audit JSON is stored losslessly as `audit/framing-independent-v1.json.xz`; its decoded hash is recorded in the manifest. Earlier studies remain intact in the parent evidence commit `9df58fb88a36c928713a3797f0d2caa7e4e4ed37`.
