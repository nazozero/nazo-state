# Second interruption: independent archive review

Reviewer: `/root/experiment_review`. No benchmark, runner, or continuation was
started by this review. Neither campaign directory was modified. The
previously agreed prohibition on continuing a continuation is retained.

## Observed state and decision

The operator reported that an empty `write_stdin` wait for session 13739
returned `aborted by user after 26.9s`, and that a subsequent probe returned
`Unknown process id`. There was no new user message asking to stop the
research. Changes in advertised tool namespaces occurred nearby, but these
observations do not establish their cause. This review does not attribute the
interruption to a namespace change or invent a normal Python signal handler
result.

The preserved continuation manifest is 357,817 bytes with SHA-256:

`38730090c7e428c1aeb50da96625d55e3ccbe0e085e902225ad576fd5b6fb31a`

It still says `running`, has no `stop_reason` or `source_after`, and contains a
continuous prefix of 253 `ok` records followed by 89 unchanged
`not_started`/`pending_continuation` records. There are exactly 506 gzip raw
members, with no missing or extra member. The last archived job is
`0253-latency-r2-expiry-inline4096-d64-q8-retain`; the next pending job is
`0254-latency-r2-expiry-inline4096-d64-f7-retain`.

This is an interrupted plan, not a normally finalized campaign. The reviewed
controller explicitly rejects any source manifest containing
`protocol_transition` with `a continuation cannot itself be continued`; it
also refuses an existing output directory and an output-bearing job. The
decision is to preserve both directories and stop collection permanently for
this plan. Changing directory names would not make another continuation
consistent with that contract.

## Why job 254 is still classified as not started

The frozen continuation controller has SHA-256
`87361552874aec09ccdf3b71557f294fc3af99307b78b62800543efc67670af4`.
Its order before each new child is:

1. Set the new record's status to `running` and assign it to the manifest.
2. Call the frozen runner's `write_json`, which writes a temporary file and
   replaces `manifest.json` before returning.
3. Call `execute`, whose first process action is `subprocess.Popen`.

Consequently a successful spawn of job 254 under this controller would follow
publication of a manifest in which job 254 was at least `running`. Later
normal progress would retain that job as `ok` or `failed`; it would not restore
`pending_continuation`. The preserved manifest instead has the exact pending
record and no corresponding raw files. Under this observed execution order,
without an external rollback of the manifest, job 254 was not spawned. A
temporary manifest write interrupted before replacement would also precede,
not follow, the child spawn. This reasoning concerns a process interruption
on the observed filesystem; it is not a power-loss durability claim.

The original job 182 remains different: the original controller did not
publish a running intent before spawning. Its possible prior unarchived
attempt is still disclosed. Thus the current archive contains 253 successful
observations and supports 253–254 physical attempts, including that one
uncertainty. The original receipt's 342–343 range remains unchanged as its
historical contract for a completed plan; that target was not reached.

## Full rejection and narrower verification

The unchanged full verifier returned exit status 1 and:

```json
{
  "schema": 1,
  "status": "failed",
  "error": "AssertionError: campaign is incomplete; no acceptance is claimed",
  "checks": {}
}
```

This result is preserved in `INCOMPLETE_FULL_GATE.json`. The separate
`verify_partial_archive.py` entry point imports only the independent
verifier's evidence checks, never either runner. It first requires that the
full gate reject this snapshot. It accepts only the pinned 253-record
manifest, checks the full planned schedule, validates every archived stream,
and leaves pending observations missing. It cannot turn this plan into a
completed 342-record campaign.

The partial verification passed at 2026-11-29 19:03:17.886925–19:03:22.792461
UTC. It verified all 506 compressed and uncompressed hashes and lengths,
3,177 independent logical checksums, 2,671 geometry states, 759 total
equations, and 807 exact histograms containing 49,445,286 samples. The old
181 records and their 362 raw files matched the original directory exactly.
There were 276 decreasing VmHWM transitions across 210 observations; they
remain recorded and are not treated as allocator fragmentation evidence.

| Mode | Archived | Planned | Permitted aggregation |
|---|---:|---:|---|
| Throughput | 190 | 190 | All 38 configurations, all five paired repetitions |
| Latency | 63 | 114 | Individual raw distributions and explicit coverage |
| Census | 0 | 38 | No formal observations or allocation conclusions |

For latency, 25 configurations have two of three repetitions and 13 have one
of three. None has the planned three repetitions. `PARTIAL_SUMMARY.json`
aggregates only the complete throughput block; it contains 512 phase/total
cells and 384 paired comparison cells. It does not pool the incomplete
latency repetitions or substitute another repeat for a missing control.

## Prespecified five-pair/four-pair sensitivity

The retained rule removes the entire 181/182 pair only for an additional
sensitivity calculation. All five pairs remain in the primary archive and
throughput summary. The ratios below are Q8 shrink / Q8 retain for native
inline4096 with 16 shards; lower elapsed time is faster.

| Phase, wall time | All five paired ratios, median | First four paired ratios, median |
|---|---:|---:|
| Full measured lifecycle | 1.029262 | 0.887963 |
| Trough read | 0.872632 | 0.850872 |
| Trough mixed50 | 1.010680 | 1.584317 |
| Regrow | 4.763239 | 4.827698 |
| Delete to trough | 0.992260 | 1.141334 |
| Final delete | 1.042278 | 0.932106 |

The lifecycle median changes direction when the interrupted pair is removed.
Its five individual ratios range from 0.393639 to 1.486304. Regrowth is slower
in every pair, with five-pair ratios from 4.065345 to 7.585995. Differences also
appear before maintenance can execute: peak-churn ratios range from 0.178372
to 0.958915 even though both variants take the same earlier code path. Those
differences prevent attribution of an apparent lifecycle speedup to shrink.
These results support neither a stable throughput win nor automatic shrink.

The capacity observation is less ambiguous. Across all five inline4096
shrink runs, table allocation reported by `allocation_size` changes from
135,299,328 to 7,927,936 bytes at maintenance while resident count remains
1,024, then returns to 135,299,328 bytes after regrowth to 16,384 residents.
Maintenance wall time ranges from 6.240726 to 29.988768 ms, with median
9.386756 ms. These are table allocation and whole-event duration observations,
not a GlobalAlloc census, RSS reclamation guarantee, service-tail estimate or
proof of reduced fragmentation.

## Source identity and delivery scope

`POST_STOP_SOURCE.json` separately records successful checks at
18:58:54.514712–18:58:55.248894 UTC: frozen HEAD
`77c844da8009131f89fba02628f563c28c0d0503`, tree
`7fe1cf71dd35a8f3a5393e63648b9f5d7a5cbb40`, all ten current/tree input files,
both original ELF artifacts, and 27 dependency packages containing 1,436
files. The manifest remained byte-identical and without `source_after`.
This is a post-stop observation, not a missing controller final receipt.

The later API-only delivery is a new source identity. The archived ELF
measured the frozen combined candidate; it must not be relabelled as a
separately measured API-only artifact. The 24-line explicit maintenance API
can be delivered on the basis of its minimal source contract, cached-hash
relocation tests, expiry/resident semantics, unchanged WAL tests, and the
completed lifecycle/geometry evidence. Its purpose is caller-controlled
capacity release with an explicit relocation/regrowth tradeoff. The
incomplete matrix does not establish a universal performance advantage,
allocator-census improvement, or complete latency validation. The retirement
change remains outside that API-only delivery.

## Reproduction and packaging

The commands used on the unmodified campaign were:

```bash
python3 -B research/capacity-round8/audit/verify_results.py \
  /tmp/nazo-q8-campaign-c1-continuation \
  --require-binaries \
  --output research/capacity-round8/audit/INCOMPLETE_FULL_GATE.json

python3 -B research/capacity-round8/audit/verify_post_stop_source.py \
  /tmp/nazo-q8-campaign-c1-continuation \
  --output research/capacity-round8/audit/POST_STOP_SOURCE.json

python3 -B research/capacity-round8/audit/verify_partial_archive.py \
  /tmp/nazo-q8-campaign-c1-continuation \
  --original /tmp/nazo-q8-campaign-c1 \
  --output research/capacity-round8/audit/PARTIAL_ARCHIVE_AUDIT.json \
  --summary research/capacity-round8/audit/PARTIAL_SUMMARY.json \
  --sensitivity research/capacity-round8/audit/PAIR_SENSITIVITY.json
```

The partial entry point accepts unchanged metadata as `.json` or `.json.gz`
and the 506 unchanged gzip members inside `raw.tar.gz`, with canonical `raw/`
member paths. If the archive includes `partial-summary.json` and
`pair-sensitivity.json` (or their `.gz` forms), it recomputes and checks both.
`--original` additionally compares the original directory in place; it can be
omitted for a portable package, whose pinned original manifest and stream
hashes retain the same copy identity. Replaying the post-stop source script
after source editing is expected to fail its current-identity gate; the
saved historical post-stop receipt remains evidence of its stated time.

The input manifests and all raw bytes remain untouched. No second recovery,
new benchmark, discarded adverse observation, or relaxed full gate is used.

### Published package verification

The published aliases for the two large derived outputs are
`results/interrupted-c1/partial-summary.json.gz` and
`results/interrupted-c1/pair-sensitivity.json.gz`. Their original audit output
names above describe the initial calculation, not an additional required
published copy. `PACKAGE.json` records both compressed and decompressed
identities. `observations.json` is omitted because it is reconstructible.

The package was independently replayed at
2026-11-29 19:09:07.778755–19:09:10.985382 UTC, with this command:

```bash
python3 -B research/capacity-round8/audit/verify_partial_archive.py \
  research/capacity-round8/results/interrupted-c1 \
  --output research/capacity-round8/audit/PACKAGE_AUDIT.json \
  --summary /tmp/nazo-q8-package-rebuilt-summary.json \
  --sensitivity /tmp/nazo-q8-package-rebuilt-sensitivity.json
```

All 506 raw streams and both packaged derived artifacts passed the same
partial checks. A separate checksum/length/copy review at 19:10:24.521368 UTC
also verified all eleven `PACKAGE.json` file hashes, all ten decompressed
metadata lengths/hashes against their original source bytes, and the total
1,753,397 bytes of gzip member content. Its findings are appended in
`PACKAGE_AUDIT.json` as `package_metadata_verification`.

- `raw.tar.gz` SHA-256:
  `69a38e9ce48615cc2d15ee576f4226bb1821bb7ab8fc03b8e0e345cff478e97a`.
- `PACKAGE.json` SHA-256:
  `d967c6c81419fe79ed68032527a309b7035a8fbc9249bd86e1c32c34c18e9423`.

The `/root/experiment_review/post_stop_source` reviewer subsequently read the
partial entry point and this interruption reasoning without authoring them,
running another benchmark, or repeating the raw calculation. That review
found no blocking issue with the full-gate separation, prefix/copy checks,
limited aggregation, sensitivity calculation, or job-254 reasoning. This is
an internal non-author review, not an external evaluation.
