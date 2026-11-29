# Q8 sealed partial evidence package

**253 of342 planned observations are archived. The full campaign is not
accepted and must not be resumed.** The unchanged full gate rejects the
missing observations. This package preserves the historical running manifests
without inventing normal finalization.

| Block | Archived / planned | Interpretation |
|---|---:|---|
| Throughput | 190 /190 |38 configurations, five repetitions each; completed lifecycle summaries |
| Latency |63 /114 |25 configurations have two of three repeats,13 have one; no completed three-repeat cell |
| Formal census |0 /38 |No formal allocator-live, cumulative-allocation, transient-peak or fragmentation result |

There are506 raw gzip streams, one stdout and one stderr per completed process.
The first181 observations/362 streams are byte-identical to the original
campaign. Physical attempts lie in253–254; only original job182 may have an
unarchived earlier attempt. Job254 did not launch under the frozen controller's
observed write-before-Popen ordering. The original342–343 target was conditional
on completion and is not an achieved count. These statements bind the sealed
snapshot. Tool-session loss is not a global absence proof for old waiting
controllers; the separate [control visibility review](../../audit/CONTROL_VISIBILITY_REVIEW.md)
records the post-lock source gate and its assumptions. Preserve this package
even if a previously unreachable controller later writes its working directory.

## Files and identities

`PACKAGE.json` records every sealed member's SHA-256, decompressed metadata
hash and byte length, coverage and source identity. This explanatory README
was added after package verification and is covered by the final repository
integrity receipt rather than included recursively in PACKAGE.json.

| File | Contents |
|---|---|
| `raw.tar.gz` |506 canonical `raw/…` members, preserving the original gzip bytes |
| `manifest.json.gz` |Unmodified253-observation continuation manifest, still `running` |
| `original-manifest.json.gz` |Unmodified181-observation original manifest |
| `plan.json.gz`, `schedule.json.gz` |Exact frozen campaign plan and schedule |
| `build-receipt.json.gz` |Original build source/toolchain/dependency/ELF identities |
| `continuation-receipt.json.gz` |The one disclosed recovery's original receipt |
| `tool-termination-receipt.json.gz` |Original controller termination and qualified process observations |
| `continue_waiting.py` |Exact historical continuation controller; retained for inspection, not another run |
| `partial-summary.json.gz` |Derived summary of the completed throughput block only |
| `pair-sensitivity.json.gz` |All-five primary and predeclared four-pair recovery sensitivity |

Measured source is
`77c844da8009131f89fba02628f563c28c0d0503`, tree
`7fe1cf71dd35a8f3a5393e63648b9f5d7a5cbb40`. The final API-only production source
is a later identity and was not independently benchmarked. The historical
harness includes the current Store source, so rebuilding a later checkout
must not inherit this package's measurement identity.

- Raw archive SHA-256:
  `69a38e9ce48615cc2d15ee576f4226bb1821bb7ab8fc03b8e0e345cff478e97a`.
- PACKAGE.json SHA-256:
  `d967c6c81419fe79ed68032527a309b7035a8fbc9249bd86e1c32c34c18e9423`.

## Verify without running a benchmark

From the repository root, with the measured source commit retained in Git:

```bash
python3 -B research/capacity-round8/audit/verify_partial_archive.py \
  research/capacity-round8/results/interrupted-c1 \
  --output /tmp/q8-partial-audit.json \
  --summary /tmp/q8-partial-summary.json \
  --sensitivity /tmp/q8-pair-sensitivity.json
```

Use new temporary output paths if those already contain work you need to
keep. This command reads metadata and raw bytes, validates checksums, logical
states, exact histograms and lifecycle arithmetic, then reconstructs the
completed throughput summary and sensitivity. It does not import or execute
the runner and never launches the benchmark. Its success means
`partial_archive_verified`, with `full_campaign_accepted:false`.

The original full verifier's expected rejection is saved in
[INCOMPLETE_FULL_GATE.json](../../audit/INCOMPLETE_FULL_GATE.json). Independent
[package verification](../../audit/PACKAGE_AUDIT.json),
[partial archive audit](../../audit/PARTIAL_ARCHIVE_AUDIT.json), and
[interruption review](../../audit/SECOND_INTERRUPTION_REVIEW.md) describe the
limits. The timestamped post-stop source audit is historical: rerunning its
current-source check on the API-only delivery is expected to fail, because
that source deliberately differs from the measured combination.

Do not aggregate missing latency repetitions, substitute smoke runs for
census, discard adverse observations, or rewrite frozen raw hash labels.
[Report](../../REPORT.zh_CN.md) and [F handoff](../../HANDOFF_TO_F.md) provide
the interpretation and the hash-contract correction.
