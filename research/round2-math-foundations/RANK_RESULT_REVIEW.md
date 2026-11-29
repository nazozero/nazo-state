# Independent audit: first rank-open result

Date: 2026-11-29 UTC. Reviewer: `algorithms_sources`. Scope: only the current independent research branch's `rank-open` run, its declared source/runner/model files and previously reviewed scratch prototype. No additional SAT search was started. Raw reviewer outputs are in `/workspace/scratch/cc4c10fe9090/rank-result-review-work/`.

## Verdict

**No mathematical verdict was obtained.** The proof-producing rank search was terminated by the operating system's file-size limit after approximately **4.497019214 seconds** of subprocess resource wall time. It did not exhaust its 300-second wall budget. The captured 32 MiB proof stream is an unfinished experiment artifact, not an accepted negative certificate and not a claimed valid proof prefix.

The root solver's return code was `-25`, corresponding to `SIGXFSZ` on this system. The runner correctly records `failed_no_new_verdict`. The result JSON still records `search_started_no_verdict`. A separate invocation of the certificate-check command rejects this JSON with exit code 1 and `result does not contain a completed finite certificate`.

No positive witness was emitted. No negative proof replay was performed, because there is no completed negative certificate to review. No feasibility, infeasibility, rank lower bound, or storage-engine performance conclusion follows from this attempt.

## Frozen experiment identity

The run records source checkpoint `bd2190e025cd25d301f01d5fd3016d3d4daf7ce3`. The review's initial HEAD matched this checkpoint. The following identities were independently recomputed from the filesystem:

| Artifact | SHA-256 |
| --- | --- |
| `prototype/src/origin.rs` | `207a2c60441d79f5b52b3ddbcbb864a6e80cf6e579f6c9421d24225cfb6c59ca` |
| Release executable | `0431972f02c0e2469543cbf2eb7ccbaa045b092786afd1e06f35843c81485f1a` |
| `prototype/Cargo.lock` | `bdd3dc58292e24604f3425442b89483787eaee5b45bdc58b6f51b9d2fddc14be` |
| `run_origin.py` | `62d3c0ab7a033039cb57fd3b002fab550e46259111df4af5831cec8e978b4857` |
| `FINITE_MODEL.md` | `6b0f9ad0f2af6d583ccc3d3735cf9c1c7d4ec6ff7b9d6e0dbe4f5de7fcfecdda` |
| `RANK_MODEL.md` | `3c8c7ab54b7fd8e6421e1ab647b13d519c39c9418d553d20b8258fcca70e7641` |

The source, lockfile, runner and both model-document bytes also match their versions stored in the declared checkpoint. The source hash is the exact hash covered by the earlier independent rank code review. The executable hash is the parent's rebuild identity, distinct from the scratch build as already documented. Hash identity is not claimed to be a separately reproduced build attestation.

The command was the frozen executable with:

```text
rank-solve 4 4 1 .../rank-open/m4-u4-d1.json canonical
```

The manifest's representation is `uniform_rank_equivariant`; negative proof output was enabled. These fields agree with the result JSON and the scope-specific command. The source's rank mode requires `u=m`; the canonical singleton flag is true. The relevant claim class, if a certificate had completed, would have been restricted to the uniformly rank-equivariant inductive family defined in the model, not all unrestricted contextual decoders.

## Exact input formula

The runner exported `rank-cnf 4 4 1 ... canonical` and recorded its digest before starting the search. The independently rehashed file is **643,942 bytes**, with **1,053 variables and 31,579 clauses**:

```text
1755edca6b0c1a484f74c2656c79737be251985ae9188923569eb627b9cd7353
```

This is byte-identical to the scratch export that was independently checked literal-for-literal against the original concrete formula. All 31,579 concrete clauses are retained under exact-rank variable substitution, with no clause deduplication. The earlier separate enumeration established coverage of all 7,034 normalized operation contexts, including all insertion gaps.

The exporter and solver are separate invocations of the same fixed executable and identical model parameters. The binding therefore uses the reviewed shared encoder, executable identity and immutable input tuple; it is not a solver-side runtime hash attestation. No evidence of source, executable or formula drift was found.

## Completed-run artifact audit

Every artifact's observed size and SHA-256 matched the finished run manifest:

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| `m4-u4-d1.cnf` | 643,942 | `1755edca6b0c1a484f74c2656c79737be251985ae9188923569eb627b9cd7353` |
| `m4-u4-d1.json` | 909 | `f97c9051f2ab665e790a34d0b95de6428480c6d1d94ad0e63e12775720bf052f` |
| `m4-u4-d1.proof` | 33,554,432 | `eae36581b389612c51154f42f69c30fcaf988314371a600d861f511a4f642ad2` |
| `m4-u4-d1.stderr` | 411 | `929f9f92de5f2f7d22b6823aa6ca0c7b14fa728ca44779c38ed019d3369cd423` |
| `m4-u4-d1.stdout` | 0 | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

The proof size equals the declared per-file limit exactly. `RLIMIT_FSIZE` limits each output file, although the manifest field is named `proof_file_limit_bytes`; the proof is the file that reached that limit in this run. The 4.497-second interval includes encoding, solver activity and any output work performed before termination. It is not a solver-only or isolated hardware benchmark measurement.

The source never reached a completed certificate report. The partial JSON contains no selected states and no checked contradiction. The empty stdout and encoding-only stderr are consistent with this outcome, but no claim about how close the solver was to a result can be inferred from them or from proof size.

## Reproducible review evidence

`initial-provenance-check.json` records the first observed manifest, exact source/binary identities and initial HEAD. `completed-result-checks.json` records all independently recomputed artifact identities, source-to-commit checks, the raw result JSON, full finished manifest, and the rejected partial-certificate check command and output. `partial-check.stdout` and `partial-check.stderr` preserve that command's raw output.

The reviewer did not modify tracked files, replay the 32 MiB stream, or launch another solver. Raw hashes above identify the original stream before any archival transformation. If the parent compresses it, retain a separate compressed-file hash plus the original byte count and digest, and verify lossless restoration; compression must not change the no-verdict classification.

Any further search requires its own declared mode/budget and checkpoint. This review records the completed resource failure, not an authorization to reinterpret or silently resume it.
