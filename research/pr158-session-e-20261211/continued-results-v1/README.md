# Session E: preserved continuation and field-follow-up evidence

This package preserves **every original member** of seven completed GitHub
Actions artifacts, including successful runs, A/A failures, ordinary controls,
source identities, actual feature receipts, stderr/stdout, and all archived
harness files. It adds an independent offline reader; it does not run any
product, service, compiler, workload, or archived harness.

Read [RESULTS.md](RESULTS.md) for all decisions and counterexamples. JSON
selection and KNN prefix have supported gains for A's combination review;
Box fields and the refresh compilation boundary retain real A/B negatives;
Vector and Field query have A/A failures and no A/B result. Neither workflow's
overall failed state is changed by successful offline evidence verification.

## Original runs and history

- [Continuation run 48771503867](https://github.com/nazozero/nazo-state/actions/runs/48771503867),
  research `3bcc3bf09b58505022c013ff760a9115b0d59a50`: JSON/refresh/KNN-tail
  succeeded; Vector failed its declared A/A validity gate.
- [Field follow-up run 48775901182](https://github.com/nazozero/nazo-state/actions/runs/48775901182),
  research `02e473354eb5e83006e0ab71a7931edebffc254b`: refresh/rebuild succeeded;
  query failed its declared A/A validity gate. Same-source
  [Engine run 48775900992](https://github.com/nazozero/nazo-state/actions/runs/48775900992)
  succeeded; product correctness and performance conclusions remain separate.
- [Earlier 308-run evidence, commit 987ccac93df01272a4a8ff7c2cb8b0ffa55b99b4](https://github.com/nazozero/nazo-state/tree/987ccac93df01272a4a8ff7c2cb8b0ffa55b99b4/research/pr158-session-e-20261211/paired-study-v2)
  remains unchanged, including the old ordinary-KV P99 counterexample and
  failed JSON A/A. These observations are not pooled with the new windows.
- [Earlier one-second Box run 48771722935](https://github.com/nazozero/nazo-state/actions/runs/48771722935)
  and [artifact 16517741293](https://github.com/nazozero/nazo-state/actions/runs/48771722935/artifacts/16517741293)
  remain failed: query A/A had four failed checks; query A/B, refresh and
  rebuild were not executed. Original ZIP SHA256:
  `e49700843c7c3ebd7715fc4d8366ca419923bdc420ce85bc5b43e7b94c2410f3`.
  The finite follow-up does not overwrite or retry that run in place.

## Lossless member preservation, not identical ZIP containers

`manifest.json` records each original artifact ID/name, original downloaded ZIP
size/SHA256, and every member path with its exact uncompressed byte count and
SHA256. Each original ZIP's size/hash was matched against GitHub's artifact API
at download. The original API responses are in `github-api-snapshot.json`.

The package contains **4,507 original members / 102,901,366 uncompressed bytes**.
Equal member byte strings share one content-addressed object. There are
**2,374 unique objects / 76,860,141 bytes**, streamed into `members.tar.xz`:

```text
bytes   4646132
sha256  b9b049634966436d825ccb8f6a9e43a57921dc2e933d3209363c0729677e628a
```

No original member was omitted or normalized. Paths, text newlines, binary
member contents, and failed observations are retained. Compression/container
headers are not promised to reproduce the original ZIP bytes: the ZIP hash is
the recorded initial-container receipt, whereas offline verification below
rehashes each preserved member and the new CAS container. It does **not** claim
to rehash or reproduce original ZIP containers absent from this package.

The original artifacts excluded product ELF and full product worktrees. This
package preserves all that was actually archived; it does not invent missing
binary bytes. Exact product source commits/trees, source-before/after file
manifests, actual Cargo features/profile and build/run binary identity receipts
are all preserved. Such receipts are narrower evidence than a fresh binary
rehash or a fresh build of the latest integration tree.

## Offline verification

Requires Python 3.11 or newer and only its standard library. Choose a new
output directory; existing output is never overwritten:

```sh
python3 review/verify.py --output /tmp/pr158-e-continuation-review
```

The reader loads the checked CAS once into memory, exposes virtual per-artifact
member paths, and never extracts the 103 MB of repeated members to disk. It
uses no prior machine paths and no network. Content bytes occupy about 77 MB
before ordinary Python metadata/results overhead.

Verification checks all object hashes, sizes and member mappings, then
independently recomputes all **1,580 runs / 92 paired case summaries** from raw
histograms, process ticks, stdout/stderr, identities, schedules and durations.
It checks actual Cargo feature/profile and source-before/after records, field
completion/model/rotation records, paired medians, original A/A gates and
sample disclosures. The new medians must equal both the archived original
summaries and the prior direct-ZIP independent review; no A/A subtraction,
metric rounding or row selection is performed.

It produces seven full reports, `compact-summary.json`, and `receipt.json`.
An exit code of zero means byte integrity and recomputation agree, not that
all original studies succeeded or all candidates should be adopted. The local
package-validation receipt is in `validation/receipt.json`; the prior
container-construction failure is retained in `validation/packaging-history.txt`.

`review/verify_zip.py` retains the numerical reader from the original direct-ZIP
audit and adds an optional member provider. `review/archive_adapter.py` only
handles that provider. `review/independent_base.py` removes the unused historical
standalone entry point and machine-path defaults; all eight reader function
ASTs are unchanged. Exact hashes and the reader adapter diff are retained in
`review/reviewer-provenance.json` and `review/zip-reader-adapter.diff`.

## Attribution limits

All seven experiments use the frozen `3207c15d75d926846fde6d3e368d4de81a4dca3d`
baseline and complete features at that revision, not latest main, ff77, or A's
subsequent integration tree. Every candidate stays independent. Ordinary KV
controls, small PSS increases, low-sample P99, old failures, and missing A/B
remain visible. Cross-node performance, current combined feature correctness,
strict global Pareto dominance, and host exclusivity are not established by
this package. See RESULTS.md for per-candidate conclusions.
