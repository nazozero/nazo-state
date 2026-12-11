# Independent HLL stream artifact verifier

Status: prepared and statically checked, with no new result artifact loaded.
No old artifact or complete research history is read. The verifier is standalone;
it imports no measured harness code and executes only read-only native Git commands.

- Frozen verifier SHA256: `197708cb0eae7e167070661499f60abc1dc0d99a6089d87c2a8b367d6e071115`.
- Static synthetic self-check: `verifier-self-check-v2.json`, 19 assertions exercised.
- Target study: published `5826c8c92c02d48efec8c3772d17a08d15bd251d`.
- Target run/job: `48820270151` / `150106892809`.
- Candidate: published `7ad07880cfc1fae6214840613ccb15e5967c8adf`; baseline `3207c15d75d926846fde6d3e368d4de81a4dca3d`.

## Input and command

Use the single original new CI artifact already downloaded directly by root.
Obtain its digest, byte length and ID from CI artifact metadata. Do not download
or rearchive any previous study. The three shell variables below must contain
those actual new-artifact values. The sample ZIP path is a future input path,
not a claim that a result has already arrived.

```sh
taskset -c 6-8 python3 \
  /workspace/scratch/024e410a9d99/g-results/hll-stream-preparation/stream_verify.py \
  --artifact /workspace/scratch/024e410a9d99/g-results/hll-stream.zip \
  --artifact-sha256 "$G_HLL_STREAM_ARTIFACT_SHA256" \
  --artifact-bytes "$G_HLL_STREAM_ARTIFACT_BYTES" \
  --artifact-id "$G_HLL_STREAM_ARTIFACT_ID" \
  --run-id 48820270151 \
  --study-sha 5826c8c92c02d48efec8c3772d17a08d15bd251d \
  --repo /workspace/scratch/024e410a9d99/nazo-state-g \
  --output /workspace/scratch/024e410a9d99/g-results/hll-stream-review-v1.json
```

The output path must be new. Exit status zero means the independent artifact
checks completed; it does **not** mean candidate acceptance. Read `study_complete`,
`unresolved`, `negative_cells`, `verification_errors`, and
`eligible_for_independent_review` separately. `candidate_accepted` stays false.
Incomplete raw prefixes and original failures remain explicitly held. Integrity
or source failures produce a preserved audit failure, never replacement measurements.

## Verification scope

The independent path checks the externally supplied ZIP digest/size/CRC, exact
published product and study Git identities, original complete manifest and Cargo
closure, clean source build receipts and explicit relocations. It compares every
frozen harness byte with the exact study commit, checks actual Cargo feature/profile
rows and recorded driver linking, then recomputes raw command/CPU/memory denominators,
histogram quantiles, complete six-pair ratios, AA decisions and all AB negatives.
The same fixed one-item HLL refresh/KV source-v1 bounds are independently recomputed.
Every persistent measurement must retain its WAL cap and exact final-checksum
reopen oracle. The two source arms' independent generic durability snapshots are
checked separately from measurement and from the small smoke invocations.

ELF bodies are only rehashed if the original artifact includes them. Otherwise
the verifier reports the original hash/link receipts and their limit. No claim
of physical host exclusivity, measured TCP client CPU or power-loss durability is
introduced. The exact CI job reference is a frozen root-verified receipt; this
script does not query that URL. The reused old raw-row/quantile/reopen checks are
embedded with their source hash; none of the prior experiment data is loaded.

The helper self-check is synthetic and no real new result has been audited yet.
Independent code review was requested, but is not claimed completed here.
