# Independent review of contextual-origin run records

Date: **2026-11-29 UTC**. Reviewer track: `/root/algorithms_sources`.

Scope: the current independent research branch's `research/round2-math-foundations/run_origin.py`, its two origin-run manifests and raw artifacts, and the exact source/build records referenced by them. No other branch, Issue, or contemporaneous candidate was read. Root files were not modified. No new SAT search, proof replay of the large unfinished stream, or hardware benchmark was run.

## 1. Open-case outcome: still undecided

The first read of `results/origin/open-case/manifest.json` already showed a finished invocation. It did **not** consume the declared 300-second wall budget:

| Field | Observed value |
|---|---|
| Instance | `(slots=4, residues=4, survivor_moves=1)` |
| Optional singleton canonicalization | enabled |
| Manifest status | `failed_no_new_verdict` |
| Process exit | `-25`, corresponding on this Linux host to `SIGXFSZ` |
| Recorded invocation elapsed time | approximately 3.846 seconds |
| Configured file-size limit | 33,554,432 bytes = 32 MiB |
| Proof file length | exactly 33,554,432 bytes |
| Raw result JSON classification | `search_started_no_verdict` |
| stdout | empty |
| stderr | only the generated-instance counts |

The signal and exact file length identify the file-size limit as the termination cause. This is **not a 300-second timeout**, and it is not evidence for SAT, UNSAT, or an asymptotic lower bound. The remaining proof stream is an unaccepted partial artifact. This review does not assert that its inference prefix was checked. The wrapper's completed-certificate gate must continue to reject the raw `search_started_no_verdict` JSON.

Acceptable statement: **“The bounded attempt ended at the 32 MiB proof-output limit without a verified verdict; the `(4,4,1)` model remains open.”**

Proof artifact SHA-256: `818804ff08b6d705f3997f42f51c12d3b0de64a13fef16e6e6781758a43d8c3a`.

Raw incomplete-result JSON SHA-256: `c0e1ef2a4d5bb818139782eb0756581c9115b851b0ca3c114a63a8d39047891e`.

## 2. Input and formula consistency

The open case is generated entirely from the frozen program and `(4,4,1,canonical=true)`. The runner does not load another researcher's witness, a previous solver assignment, an adaptive clause file, or a runtime external candidate. The same encoding and proof checker were used for the anchor suite. No claim is made about a physically isolated CPU: this is a finite correctness search, explicitly not an engine benchmark.

The raw counts were independently checked without invoking the Rust state enumerator or a solver. For each residue/empty pattern, discard any residue occurring more than twice. If `k` distinct residues occur, its exact-identity fiber has `2^k` arrangements. Summing fiber sizes and pair counts gives:

| Quantity | Independent result | Raw result |
|---|---:|---:|
| Exact states / Boolean variables | 3393 | 3393 |
| Visible patterns | 557 | 557 |
| Pairwise decoder-uniqueness clauses | 11152 | 11152 |
| Operation-closure clauses | 20424 | 20424 |
| Required empty-state unit | 1 | 1 |
| Canonical singleton units | 2 | 2 |
| Total clauses | 31579 | 31579 |

The previous pre-search review established that the two singleton units preserve feasibility in this fully position-symmetric model and checked all 40,848 target-instance zero/one-move neighborhoods. This result review does not silently strengthen those model assumptions.

## 3. Manifest and source/binary identity checks

Both manifests were checked against the current files. All declared raw artifact lengths and SHA-256 hashes matched, including the open-case proof stream. The source hashes also matched the files stored at each manifest's recorded Git commit.

| Recorded item | Value / observation |
|---|---|
| Anchor source commit | `085fc1bddefaeff66df2eba5e312f9cbb05fe3a5` |
| Open-case source commit | `4433585fca24782de1a2e37f94fd446013b4a801` |
| `prototype/src/origin.rs` | `6b173020eaf293d0a5137802fa16b182ad386e0db84993c33d2a462d6ac181b0` in both |
| `prototype/Cargo.lock` | `bdd3dc58292e24604f3425442b89483787eaee5b45bdc58b6f51b9d2fddc14be` |
| `run_origin.py` | `1f7402cee32b16f2a5b75c9930b85124f85795445caa35ffef19bbb0405760e7` |
| Executable SHA-256 | `df257f4ee8c4f9ab3a01a97e14a0e1eda323e95cf370b9df12f48247b564ad0f` in both |
| Executable type | Linux x86-64 ELF, with debug information |
| Toolchain recorded and previously independently invoked | Rust 1.100.0 / LLVM 23.1.5 |

`Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `FINITE_MODEL.md`, and `run_origin.py` were additionally compared byte-for-byte with both recorded commits; all matched. The restricted Git status for the reviewed source/configuration paths was clean. The runner's source glob also records `moment_audit.rs`; hashing that file does not make it an input to the origin algorithm, whose binary target is explicitly `src/origin.rs`.

**Provenance limit:** a source hash and an executable hash identify two artifacts; they do not by themselves prove that the executable was built from that source. The preserved guarded-build log reports a successful release build, and root had exercised the guarded binary, but this review did not perform a fresh release rebuild or compare reproduced executable bytes. Do not call this a reproducible-build attestation. Correct mathematical claims ultimately require independent certificate replay against the exact frozen encoding; the open case has no accepted certificate to replay.

## 4. Runner behavior and remaining claim pitfalls

The runner writes a manifest before launching cases, writes a `started` trial record before each process, flushes and fsyncs JSON, refuses an existing suite manifest, and refuses an existing per-case JSON. It runs cases sequentially, with fixed suite parameters and no adaptive retries. On timeout/nonzero exit it preserves the case files, records hashes and exit status, and stops before later cases. These behaviors support a recoverable record of this run.

The following distinctions must remain explicit:

1. **The size limit applies to every regular file written by the child**, not just the proof. `proof_file_limit_bytes` is a convenient label for the intended dominant output, while the actual mechanism is `RLIMIT_FSIZE`. Here the proof reached the cap and the other files are tiny, so the cause is unambiguous.
2. **Elapsed invocation time is not pure SAT solving time.** The timeout covers encoding, solver work, proof closing, certificate verification, and final report writing. `search_resource_wall_seconds` must not become an engine throughput or solver-only speed metric.
3. **`completed` means exit code zero.** The Rust program's completed classifications and verification gates, followed by independent replay, supply the mathematical conclusion; the runner status alone does not.
4. **A killed process may have progressed internally without leaving a usable certificate.** Neither internal progress nor the size of the partial proof licenses a verdict. A proof prefix cannot be promoted to UNSAT.
5. **The hashes are pre-run identity records and post-run artifact records, not filesystem isolation.** No concurrent edit was found in the checked source/configuration paths, and current hashes match. The runner does not itself lock the source tree or executable. The recorded Git commits and per-file hashes must remain attached to any result.
6. **Future build provenance can be made more explicit without changing this experiment's conclusion.** Record the exact build command, relevant flags/environment, target, manifest/model hashes, and post-build executable hash in one build record before a later run. The current commit and supplemental checks already preserve these source files; missing build attestation does not turn an undecided run into a theorem.
7. **Evidence writing is recoverable but not a transaction protocol.** `save()` writes the manifest in place, so an external crash during that small write could truncate it. There is no evidence of that here: both manifests parse and their artifacts match. The pre-search Git checkpoint remains the durable recovery anchor.

No parameter change or retry is recommended as an automatic continuation of this run. Any next experiment should have its own preserved declaration and output directory, leaving this capped attempt intact.

## 5. Anchor records: established controls, not new general results

The anchor JSON files report the following outcomes, with all their recorded bytes/hashes verified in this pass:

| Instance | Recorded classification | Recorded certificate |
|---|---|---|
| `(2,3,0)` | finite UNSAT with checked proof | 389-byte proof; 258 checked steps |
| `(2,3,1)` | finite UNSAT with checked proof | 741-byte proof; 313 checked steps |
| `(4,2,0)` | finite feasible witness | 16 selected states; 64 operation obligations |
| `(4,3,0)` | finite UNSAT with checked proof | 16,019-byte proof; 10,092 checked steps |
| `(4,3,1)` | finite feasible witness | 128 selected states; 698 operation obligations |

Root reports replaying all certificates and checking the positive witnesses with the historical independent Python checker. This pass inspected the stored results and their manifest binding; it did not repeat all certificate replays. The separate pre-search review had already tested the guard against forged input axioms and a genuine nonunit contradiction.

The 128-state positive witness is an alternative witness for an already known feasible control. The SAT encoding does not minimize selected states or decoder cost, so this count is not a proof of the smallest decoder, optimal representation, improved query work, or an original storage algorithm. Anchor agreement increases confidence in the encoding/checking pipeline; it does not decide the open instance.

## 6. Reviewer artifacts and status

Saved in `/workspace/scratch/cc4c10fe9090/origin-review-work/`:

- `result-manifest-checks.json`: source/binary/raw-file hash and size comparisons.
- `result-source-commit-checks.json`: configuration/model/runner comparisons against both recorded commits.
- `open-case-independent-counts.json`: independent projection-fiber and occupancy counts.
- `anchor-declared-outcomes.json`: compact extraction of the anchor files' reported classifications and verification metadata.

**Final classification:** the five controls have preserved completed result records; the `(4,4,1)` attempt is **undecided after proof-output-limit termination**. Its failure record is internally consistent and suitable for checkpointing as a failed bounded experiment. There is no accepted open-case theorem, no new performance result, and no merge recommendation in this review.
