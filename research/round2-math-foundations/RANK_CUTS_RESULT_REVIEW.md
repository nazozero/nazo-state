# Independent result review: CP11 rank-cuts run

Date: 2026-11-29 UTC. Status: **review complete; draft for root integration**.

Reviewed checkpoint: `965965cf703aed86b7ed3a4cd4dc49ee51ba57fe` (CP11).

Reviewed run directory: `research/round2-math-foundations/results/origin/rank-cuts/`.

Reviewer scope: read-only examination of the terminal run, source/build/formula bindings, runner behavior, and raw files. No solver, native proof replay, source build, engine benchmark, or prolonged wait was executed. No tracked file was edited. The accompanying `rank-cuts-result-audit.json` records the independent comparisons.

## Accepted outcome

**NO VERDICT. The process terminated with `SIGXFSZ` at the declared 32 MiB proof-file limit.**

This is neither a SAT result nor an UNSAT result. It does not refute the rank-equivariant model, does not produce a complete representation witness, and says nothing about storage-engine performance. The run consumed approximately 4.1363 seconds of recorded wall time, so it did not exhaust its 300-second wall budget.

The evidence supports the following precise statement: the configured process reached the output-file-size cap and terminated before it published a completed certificate report. The available files do not establish whether the solver had internally computed an answer before termination. A capped proof stream is not accepted merely because it is large or because a different preflight certificate was valid.

## 1. Terminal-state evidence

| Observation | Independently checked value |
|---|---|
| Number of declared trials | One: `m4-u4-d1` |
| Mode | `rank-cuts-solve 4 4 1 ... canonical` |
| Representation | `uniform_rank_equivariant` |
| Encoding | `rank_coverage_full_partial_multiplicity_v1` |
| Manifest terminal status | `failed_no_new_verdict` |
| Process return code | `-25` |
| Host signal mapping | Python's platform signal definitions identify signal 25 as `SIGXFSZ` |
| Configured file-size limit | `33,554,432` bytes = 32 MiB |
| Actual native proof length | Exactly `33,554,432` bytes |
| Recorded search-resource wall time | `4.1362987459997385` seconds |
| Declared wall budget | 300 seconds |
| Start / finish | `2026-11-29T02:42:05.727158+00:00` / `2026-11-29T02:42:09.896597+00:00` |
| Standard output | Empty, zero bytes |
| Standard error | 713 bytes; only the exact `encoded {...}` formula-count report |
| Result JSON | `classification = search_started_no_verdict` |
| Completed verification / selected states | Both absent |

The checked `run_origin.py` applies `resource.setrlimit(resource.RLIMIT_FSIZE, (LIMIT, LIMIT))` in the solver child's `preexec_fn`, with `LIMIT = 32 * 1024 * 1024`. A timeout is handled separately and would be classified `wall_budget_exhausted_no_verdict`. That branch was not recorded here. The signal, exact proof length, configured limit and absence of another large output consistently identify the proof-output cap as the terminating resource.

The checked Rust source first writes and synchronizes a `search_started_no_verdict` JSON record. It then enables native Varisat proof output, invokes the solver, closes the proof, and only later verifies a positive witness or negative proof and publishes the final report. The preserved JSON is exactly the pre-solve record. Its presence is evidence of recoverable progress, not a completed certificate.

## 2. Source and build identity

Every manifest-listed Rust source was hashed independently and compared both with the current file and with its Git blob at CP11. All comparisons passed. The same check passed for `Cargo.lock`, the three model/proof documents, the RUP result record and the runner. `Cargo.toml` was separately checked against the root build record and CP11.

| Binding | SHA-256 |
|---|---|
| `prototype/src/origin.rs` | `d10e7b422476e32d87ba5560c359836b50a2a8581bfe7a001f7f93bec9519c10` |
| `prototype/Cargo.lock` | `bdd3dc58292e24604f3425442b89483787eaee5b45bdc58b6f51b9d2fddc14be` |
| Root `prototype/Cargo.toml` | `5c2e5e7b9450bc52159fcd485528afa2fdfe2082a8d24483ade825a0ba6cd45c` |
| `run_origin.py` | `e1d1462030df0f0f0177c997b8a9d152782dd8e8e7d3d5f55d4c8268cdd00d6f` |
| Actual release executable | `f057db6823e2df2092725b79aeff67e7f1712d261585b3a4c90f25e8559a3b7f` |

The executable hash is the same in the **root preflight build record**, the run manifest and the independently read executable. The recorded compiler identity also matches the installed compiler's fresh `rustc +1.100.0 -Vv` output: Rust 1.100.0, commit `0ef1bc386059596dada8fb65b50425aab2ea637a`, host `x86_64-unknown-linux-gnu`, LLVM 23.1.5. The Cargo file's Edition 2024 declaration belongs to the checked CP11 input.

The stored test, Clippy and release-build logs match their recorded hashes and zero exit statuses. This review verifies the recorded source/build/binary chain; it does **not** claim a fresh independent rebuild or byte-for-byte reproducible compilation.

The earlier scratch `READY_MANIFEST.json` contains a different executable and Cargo-file hash. It is not the executable asserted to have run here. Root explicitly rebuilt the integrated package and froze that build in `results/origin/rank-cuts-preflight/root-build-record.json`. The origin source, lockfile and exact target CNF agree across these stages; the run executable agrees with the root build. These two build records should remain distinct in the archive.

## 3. Exact formula identity

The preflight `target.cnf.xz` was decompressed in memory and compared **byte for byte** with the run's CNF. Equality passed. Its compressed length/hash also match the preflight archive record.

| Property | Checked result |
|---|---|
| DIMACS header | `p cnf 1053 31724` |
| Actual clauses | 31,724 |
| Literal range | Every nonzero literal is within variables 1–1,053 |
| Clause syntax | Every clause terminates with zero; no internal zero |
| CNF length | 657,130 bytes |
| CNF SHA-256 | `569f3586bb9d06a57863c3b9aba9e6e058f3419dd0206be9bd19c073357eee68` |
| Preflight/run/report counts | Equal |
| Added-cut counts recorded | 49 coverage + 48 full homogeneous + 48 partial homogeneous = 145 |
| Base clause count recorded | 31,579 |

The runner also checks this exact CNF hash before starting the `rank-cuts` solve. The source dispatch uses `rank_cuts_encode` for both `rank-cuts-cnf` and `rank-cuts-solve`. No evidence of a source or formula substitution was found.

This audit did not regenerate the formula or reprove its model correspondence. The exact equality ties this run to the previously reviewed preflight formula. The RUP-equivalence record is also hash-bound to CP11 and the run. The 145 redundancy checks certify consequences of the base formula; they do not themselves certify that either formula is satisfiable or unsatisfiable.

## 4. Raw artifact identity

All five run artifacts listed in the terminal manifest were independently rehashed and checked for exact length.

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `m4-u4-d1.cnf` | 657,130 | `569f3586bb9d06a57863c3b9aba9e6e058f3419dd0206be9bd19c073357eee68` |
| `m4-u4-d1.json` | 1,328 | `46519cad39f4a82ce32e3b0ab3d9a1cca5a85ede231bbf40c40dbbf0ec54ad60` |
| `m4-u4-d1.proof` | 33,554,432 | `01710c7b80f53bae01219e78e5a78de06302add7e27f096112b845ac3fedb838` |
| `m4-u4-d1.stdout` | 0 | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `m4-u4-d1.stderr` | 713 | `3d49c0058bf6f26e7384e59bf5e29286097902af8d5db4ced35a17bdc253748a` |

The proof file is a capped stream. No validity, contradiction, or successful native-proof completion is claimed for it. It should be preserved as raw failed-run evidence with that classification; compression must retain its exact raw hash and length.

## 5. Consequences and next action

The independent result is **consistent with the runner's conservative terminal classification**. No corrective change to a SAT/UNSAT verdict is needed because no such verdict was published. The finite question remains open at this checkpoint.

No SAT witness check or UNSAT native replay was triggered: neither complete certificate exists in the reported result. In particular, do not invoke proof composition from the successful RUP preflight alone. A future negative result would still require a complete native contradiction proof checked against this exact augmented input, plus the bound redundancy evidence relating it to the base formula.

Immediate action for root: checkpoint the terminal manifest, capped-stream evidence, this review and its machine-readable identity checks. Any follow-up solve must be a separately declared experiment with an explicit reason for changing its resource or proof strategy; this review performs and recommends no automatic retry. The observed four-second termination is resource-accounting information, not evidence that the mathematical case is easy, hard, satisfiable or impossible.
