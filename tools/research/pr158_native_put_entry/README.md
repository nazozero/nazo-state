# Frozen Native put entry default-release study

Status: **HOLD; prepared only**. This helper has not compiled a product, produced a new ELF, launched a product or measured a performance window. Python negative controls exercise only the controller adapter. Singleton, Bridge and the new entry split retain their separate HOLD status.

## The two exact public sources

| Arm | Commit | Tree |
| --- | --- | --- |
| P: c721 plus the common service oracle | `891f29c29b688577e89af75128fa0ad25aaea83b` | `ef5ff7c1ec864ba78bc338cf73f31d805bc33613` |
| N: P plus singleton, Bridge and the small put entry | `b0ed86cabe24c761bcf6df81d4eba8b1385c0b78` | `88e5d31bcbc8956659e7b829a8024bd5a1175a61` |

No F/typed, Lua or Counter candidate belongs to this comparison. The old Bridge results are retained counterexamples and case-selection evidence; this is not a rerun of their old source or nine-CPU environment.

## Minimal push-based CI wiring

`.github/workflows/pr158-native-put-entry-build.yml` runs only on the exact study branch and helper/build-workflow paths. It uses one `ubuntu-24.04` x64 job, compiles P/N once, prints bounded new frame/caller evidence, and uploads `native-put-entry-audit-RUN_ID` separately from `native-put-entry-elf-RUN_ID`. No workflow dispatch writer is required.

After actual machine-code and semantic review, root copies the generated review template to `research/pr158-session-a/native-put-entry-study-20261212/REVIEW.json`, completes the exact receipt binding and `artifact.run_id` / `artifact.name`, and commits it on the same branch. Only that exact path triggers the separate measurement workflow. It has `actions: read`, consumes the named artifact from the fixed producing run, and performs no cargo/rustc step. The root-reviewed JSON lives outside `input_identities`; changing only that review does not retrigger the build workflow.

No initial REVIEW.json is included. Neither workflow relies on a skip-CI marker, and the public `ci.yml` is unchanged. Job completion and retained artifacts never imply performance acceptance.

`provenance.json` records byte-identical reuse of the d8df global builder, contracts, Rust driver, measurement and process counters, plus the existing CI144 R2 owned-group supervisor. New code is limited to the fixed-source adapter, machine-code evidence, receipt gate and failure-directory retention. Keep these files at `tools/research/pr158_native_put_entry` so the original builder resolves the repository root correctly.

## Stage 1: one stock build per arm, then HOLD

After root approves this helper, install Rust 1.100.0, `nm` and `objdump` on **Linux x86_64** and resolve the two exact source commits with native Git. The helper refuses a dirty controller checkout.

```sh
python3 -B tools/research/pr158_native_put_entry/study.py build-code \
  --output /tmp/pr158-native-entry-build \
  --work /tmp/pr158-native-entry-build-work
```

Both output paths must be new. Each arm gets its own detached worktree and a never-used target. Only Cargo registry source downloads share `CARGO_HOME`. The original builder checks all local first-party artifacts have `fresh=false`, records actual core-library/service-library/service-binary rustc invocations, and verifies O3, CGU1, ThinLTO, debug 1 and the complete default feature graph. The adapter additionally binds each actual rustc `.rs` input and output directory to that arm, recording its Git blob and byte hash. HEAD, tree, test names, compile duration or a green job cannot substitute for these checks.

The Native driver links the exact core rlib from that arm's full service build. The Commands driver links its exact service and core rlibs and serves both public Embedded APIs. One wire driver is compiled and shared by both arms. Every compiled ELF is frozen before timing. A completed arm's target is removed only after its artifacts are retained; no other target, cache or working tree is deleted.

The build stage produces:

- `payload/receipt.json` and the exact product/driver ELFs under `payload/{baseline,candidate,shared}`. This is the only binary payload a later measurement needs.
- `audit/machine/`: selected actual function bodies, instruction/call records, frame summaries and P/N normalized diffs for **both the service ELF and Commands-driver ELF**. Request uses the same Commands-driver ELF.
- `audit/{baseline,candidate}-manifest.json`, actual rustc receipts and `build-plan.json`.
- `audit/binding.json` and a default-HOLD `review-template.json`.

Retain the small audit separately from the binary payload. The CI may publish each new artifact once. A subsequent measurement consumes the existing binary artifact once by its exact artifact ID; it does not rebuild, repack sources, or transfer binaries through model text. If the measurement uses another runner, the new host and affinity are recorded and both arms still use these same frozen ELFs. No build-host absolute performance comparison is made.

The original build output also retains linked rlibs and raw Cargo logs. They are not needed in the measurement payload; their identities remain in the audit. Preserve `status.json` and command stderr on build failure. An OOM or budget failure is HOLD, not permission to change the release profile.

## Machine-code prerequisite

The old `0x1e8` evidence was x86_64 Commands code from 5ae8467b. It is only the motivation for this new check. The new stage requires actual x86_64 PIE ELFs and refuses ARM or an unknown layout; it cannot turn the old x86 observation into a cross-architecture pass.

For each actual new N service/Commands ELF, the necessary screen requires a unique put entry, a distinct and resolved out-of-line `put_with_deadline`, no unknown stack adjustment, a maximum entry reservation of 128 bytes, at most six entry pushes, and no increase in the selected callers' entry reservation/push/spill counts. Required callers cover Database put, command dispatch and engine execution; Commands additionally covers the Embedded dispatch closure and public command/request/execute chain. Missing, empty, ambiguous or oversized symbols remain HOLD.

These prefix/frame conditions are **necessary, not sufficient**. Root must inspect the actual None branch, confirm it does not enter the old general frame/spill path, verify Some calls the separate helper, and check the complete selected callers for moved work. The audit retains full selected bodies and diffs for this purpose. It does not infer that GET's old regression disappeared.

Root fills a copy of `review-template.json` with a named/time-stamped review, exact receipt/dossier hashes, evidence notes for both ELFs, and same-source semantic-oracle evidence for P and N. Only `PASS_FOR_MEASUREMENT` permits timing. Failed necessary conditions, unknown evidence, an unreviewed branch/caller, a stale receipt or a modified ELF all stop before the first timing window. A successful `build-code` job always ends in HOLD pending that review.

## Stage 2: consume the frozen ELFs without compiling

Place the first-stage payload and reviewed receipt on the measurement runner through the CI's artifact mechanism, without altering bytes. Restore of an artifact's lost executable permission is allowed only after its hash and size pass. No linking, stripping or other binary rewrite occurs.

```sh
python3 -B tools/research/pr158_native_put_entry/study.py measure \
  --payload /tmp/pr158-native-entry-payload \
  --review /tmp/pr158-native-entry-review.json \
  --output /tmp/pr158-native-entry-measure \
  --work /tmp/pr158-native-entry-measure-work
```

The `measure` path has no cargo/rustc invocation. It verifies the root review, sources, separate build roots/targets, `fresh=false` receipts, controller identities, every actual ELF and the common wire inode. It freezes the complete schedule before timing. The private measurement child also verifies the plan hash, exact cases and schedule before launching a driver.

The original global topology policy groups known physical cores and divides the allowed CPUs into disjoint service/client masks. This study requires at least four logical CPUs, known physical separation, and a cgroup CPU quota consistent with the visible affinity. Missing evidence or insufficient capacity is HOLD; no fallback to the old hard-coded 0–3/4–7/8 masks exists. Actual build and measurement hosts, masks and TCP client pin sharing are recorded. Physical host exclusivity is not claimed.

## Fixed panel and original decision rules

All cases are Memory, 64 keys per client, 8-byte keys, 32-byte values and pipeline 16 for scalar operations. Queue8192 retains its original 64-command whole-batch contract. Each window targets five seconds, with the original 1,000-batch execution floor, 10,000-batch tail diagnostic, 20-second driver ceiling and 100,000,000-batch bound. The complete measurement owner has a fixed 3,600-second budget. There is no retry, replacement or adaptive extension.

| Surface | Required workloads |
| --- | --- |
| Native | GET, SET, mixed20 |
| TCP one connection | GET, SET, mixed20 |
| TCP four connections | GET, SET, mixed20, mixed50 |
| Embedded command | GET, SET, mixed20 |
| Embedded request | GET, SET, mixed20, queue8192, mixed50 |

There are **18 cells**. One pair contains **two arm windows**. Each cell gets four AA pairs (P versus the same P ELF: eight windows), and then four AB pairs (P versus N: eight windows) only if its AA gate passes. All 144 AA windows precede any AB window; the total is at most **288**. Failed AA cells have **zero AB observations** and remain inconclusive. The mandatory prior Bridge counterexample cells are tcp/get, tcp4/set, commands/mixed20, request/set and request/queue8192. The inherited singleton layer also requires tcp4/mixed50 and request/mixed50; mixed20 does not replace those two controls.

`framework.aa_reasons`, `Study.phase`, `pair_report` and all original AA/AB thresholds remain byte-identical. AA rejects incomplete/incorrect/budget-stopped/time-short/sample-short rows. Median/individual AA ratio limits remain 5%/20% for throughput, 7.5%/25% for CPU and 15%/35% for P99; each RSS/PSS pair uses max(5%, 4 MiB). Existing AB adverse alerts and memory deltas remain visible. The 10,000-batch tail diagnostic is not silently promoted to an execution gate. No Counter gate6 rule is borrowed.

P99 covers a complete closed-loop batch including reply checking. TCP4 combines the four original histograms; it is not a single-command P99. TCP retains service, clients and total CPU/RSS/PSS; Native and Embedded retain the complete driver cost. No mapped pages, reply work or histogram costs are subtracted.

An additional preregistered **interpretation HOLD** sums measured client CPU on each actual shared client pin. Any window above 80% busy on a pin cannot be counted as a demonstrated service improvement. This does not relax or replace the original AA gates, does not subtract CPU, and is not itself proof that the clients could never constrain a result. Raw per-client and total counters remain available for root's assessment.

The unchanged measurement routine joins drivers and services. The adapter conservatively leaves failed storage unmodified until the outer owned-group supervisor proves quiescence; it does not hash, archive or remove unknown writers' directories. Successful raw evidence uses the original archive routine. The outer owner signals only its own group and records wait/group-absence proof. No namespace-local process scan is treated as global resource ownership.

`result.json` distinguishes incomplete/capacity HOLD from completed descriptive evidence. `performance_accepted` is always false. CI success means execution success only. Adoption still requires root's assessment of all ordinary and Embedded cases, P99, CPU, memory, semantic evidence and the retained adverse results.

## Review and local validation scope

Before publication, independently review: `BuildCode.build_independent`, `verified_payload`, the machine-code necessary screen and selected caller coverage, the private-child plan binding, resource allocation, and failed-directory ownership. `test_study.py` contains only lightweight negative controls for stale compilation receipts, same-target aliasing, post-review ELF mutation, missing review/semantic evidence, old stack frames or moved caller spills, unsupported architecture, client pin saturation, AA-ineligible skipping and retention of unknown writers. They do not execute a product or compiler and are not performance evidence.
