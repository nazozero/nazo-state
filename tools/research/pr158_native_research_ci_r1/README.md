# Independent Native correctness and O3 CI research, R1

**Source-only preparation. This package has not been imported, compiled or executed locally. Root publishes and executes the workflow. No performance acceptance is implied.**

## Fixed source pair

The workflow checks out candidate `589de02f2d7cf330d1a45efc34a054037c0728c9` and its exact direct parent `52b820cfdd12dd49a935c78ea9f60ed6f7985717`. The public tree IDs and 15 actual source-file content identities are in `source-contract.json`. Public commit/tree IDs were supplied by root; this preparer verified the content against the corresponding local common parent `939ddcb0` and candidate `163fa531`. The CI checks exact public HEAD, tree, cleanliness and those content identities before compilation. The only publication distinction reported by root is the regenerated source manifest; this package does not substitute old local HEADs for those public identities.

This pair removes per-shard owning `Arc<Totals>` and borrows the store-owned totals at the existing lock-acquisition boundary. Old write guards already borrowed totals: **this is not removal of a per-command Arc clone.** Initialization/destruction and layout can improve, while argument passing, field access or generated code can regress. Both are falsifiable outcomes. The reviewed production changes and meaningful common oracles remain independent of Singleton, controlled-upsert, lazy-usage or outline research candidates.

## Publish and invoke

Copy this entire directory, without changing the pinned files, to `tools/research/pr158_native_research_ci_r1` on a research commit. Copy `pr158-native-totals-ci-reset2-r1.yml` to `.github/workflows/` on branch `research/pr158-native-totals-ci-reset2-r1`. Root performs this publication; it is not a PR158 production adoption or merge. The workflow uses Ubuntu 24.04, exact Rust 1.100.0 and a 90-minute job deadline. The inner owned-job deadline is 70 minutes so cleanup and artifact upload have time to finish. No Rust cache action or reused unknown target is used.

The workflow command is:

```sh
python3 harness/tools/research/pr158_native_research_ci_r1/ci.py --source source --private native-private --output native-results
```

All source, private and public roots must be separate and unused as specified. Every compiler, test or measurement invocation belongs to a single owned process group. No helper in the invoked chain intentionally creates a nested session. The supervisor is copied exactly from the reviewed CI144 R2 implementation: it signals only while its child has not been reaped, then only checks process-group absence. An unknown cleanup state means receipt-only preservation, not hashing or copying possibly live evidence. No global process scanning, cross-job kill or heavy-lock bypass is performed.

## Stages and actual validation

1. Fetch locked dependencies. Create fresh private test/release target directories with owner receipts.
2. Run the exact restored `native-pair-gates.py`: default plus fixed-clock and all features, each for common parent and candidate, four complete Native library test binaries. The wrapper checks actual fresh Cargo artifacts, exact feature/profile contracts, identical pair rosters, every test status, both common Totals tests, three real ACK/kill/reopen parent tests and exactly the two ignored child helpers. A selected subset cannot satisfy this gate. Completed stage-copy ELFs are gzip archived only after hash/length roundtrip; Cargo target originals are never deleted by that archive step.
3. Build four normal Native closures: default parent/candidate and full parent/candidate. **All four normal builds use the same physical source directory**, switching exact Git HEAD between builds and cleaning core plus LinuxIO each time. Dependencies may be reused within this one job. The missing original `native-build-r1` wrapper is not claimed recovered: `build.py` is an explicit narrow reconstruction from the restored Native capability builder branch. Checked-in release profile, original parameters and the ordinary Rust driver remain fixed.
4. Only after every build has completed, run the declared Memory panels serially. Ordinary and capability drivers link against the exact same full normal-library closure for each full role. No compiler, ELF hashing, gzip, archive or report analysis overlaps a timed child interval. Between panels, identities and completed outputs are checked. The job makes no claim about other work on the CI host.
5. Independently reconstruct histogram sample counts and nearest-rank P50/P99, throughput, CPU per original unit and RSS/PSS from retained before/after numeric process samples. Report every block and all three comparisons (`c0/p0`, `c0/p1`, `p1/p0`) for all five metrics. Source identity, exact order, feature union, effective durability, shape, real final-state verification, minimum batches and duration are checked first. There is no automated winner/acceptance decision.

## Compilation and measurement contracts

| Item | Fixed contract |
|---|---|
| Compiler | rustc 1.100.0, commit `0ef1bc386059596dada8fb65b50425aab2ea637a` |
| Correctness | O0, debug assertions and overflow checks enabled, debug info 0, CGU256; full library rosters |
| Normal libraries | O3, ThinLTO profile, debug info 1, global CGU1; actual fresh core and LinuxIO artifacts and verbose compiler commands |
| Drivers | O3, ThinLTO, debug info 1, CGU1, edition2024; no native CPU specialization |
| Default normal Native | default, fixed-clock, persistence, probabilistic, timeseries, vector |
| Full normal Native | default, fixed-clock, json, key-watch, persistence, probabilistic, search, timeseries, vector |
| All-feature gate | full union plus postcard-codec and sharded-bytes |
| Roles | p0 parent, c0 candidate, p1 exact same parent ELF A/A; equal-length role/path names |
| Timing | 3 blocks, 1500 ms target, minimum1000 measured batches, maximum60000 ms, seed158, original shuffle/sample order |
| Affinity | Require at least4 allowed logical CPUs; first half for Native, last CPU reserved as unused client mask; record actual topology and reject different Native shard counts (expected256) |
| Latency | Whole checked batch, nearest-rank upper histogram bin bound; not per-command P99 |
| CPU/memory | Native includes the driver; CPU delta spans original barriers; RSS/PSS are end snapshots, with peak RSS also retained |

All sample outputs preserve raw histogram files and the numeric before/after process samples produced by the original R3 runner. Those samples are **not literal retained `/proc` file contents**. Success artifacts contain normal driver ELFs, full build/test logs, actual Cargo rows, normal-library hashes before and after linking, test ELF gzip copies, role-view manifests, frozen panel orders and all raw rows. Alias ELF bytes are already present under builds, so the public archive preserves alias manifests rather than duplicating the same bytes for every panel. Absolute execution paths are provenance, not claims that they remain available after artifact download.

## Initial scope: 324 cells

`plan.json` is executable scope. Ordinary Memory has 9 workloads ×2 compilation feature unions ×3 roles ×3 blocks =162 cells. Full-build capability controls have 9 contexts ×2 workloads ×3 roles ×3 blocks =162 cells. All initial shapes are64 active/resident keys,32-byte values,8-byte requested keys and original pipeline16. PUSH still reports32 LPUSH units with its reset DEL timed (row pipeline33); queues report64 operations per batch.

The control contexts are none, LRU, LFU, LRM, unrelated live WATCH, persistent observer, matching Search prefix, nonmatching registered Search prefix, and nonmatching prefix after a real query. The inherited controls validate activation and every final source value/projection membership after timing. The new WATCH control retains real public `watch_keys` tokens on distinct unrelated keys and verifies them under each key's guard after measurement; it does not fabricate product hooks or re-register during timing. Randomized routing does not guarantee a watch on every shard, and this is not a matched-key one-shot WATCH benchmark. The original persistent observer remains a separate control.

Ordinary uses the original owned `Native` driver; capability controls use the original borrowed `Native<&ByteStore>` driver. Compare only equal source-driver/feature contracts within each panel. Full/default differences are compilation-feature isolation contrasts, not interchangeable source-effect estimates. A/A variation, three-block direction and small percentages are not causal proof. The profile and source-pair checks do not prove a whole-PR regression is resolved.

## Declared follow-up, not executed by R1

`plan.json` records working-set4096, value widths4KiB/512KiB,64 active keys with1M resident keys and fresh ordinary Write/Sync experiments with real close/reopen and conservative WAL bounds. These require a new frozen execution plan; R1 does not silently run them. The restored runner supports the general parameters; capability controls are Memory-only. Queue8192 stays Memory-only. No group-mode substitution or power-loss claim is allowed. Fresh ordinary persistence would not itself prove cross-build safety of existing Search catalogs; that independently discovered correctness boundary is outside this Memory-first packet. A main baseline can later be added from an exact normal artifact with a compatible driver/compiler/profile, but no historical numbers are pooled into this first candidate experiment.

## Source provenance and static checks

`restored-inputs.json` identifies the recovered helpers. `ordinary-runner.patch` and `controls-runner.patch` show only Native-only entry rejection and moving failed temporary-file copying after known driver wait/log close. Successful timed work is unchanged. `controls-watch.patch` contains only WATCH setup/postverify additions to the inherited full control driver. `owned.py` reuses exact reviewed supervisor functions. `author-static-proof.json` reports syntax/source comparisons only; it is not independent review or runtime validation. `preparation-failures.json` preserves the source-generation/static-check corrections, including the original push-unit assumption. Unknown Popen assignment-gap ownership remains conservatively bounded by the outer process-group quiescence check, not an adversarial process-identity guarantee.
