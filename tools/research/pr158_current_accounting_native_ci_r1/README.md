# Current d349 accounting-cache Native paired CI, revision 1

## Product identity and scope

This source-only kit compares the independent current-d349 accounting-cache port. It contains no product change, previous measurement, or performance acceptance. Root publishes and executes it after source review.

| Role | Published commit | Tree |
| --- | --- | --- |
| Parent/common | `d34931731a2aeb5585c93c7d323a76c079c8ea8c` | `2218144dc373dc1ea7c5b4f02f0d773a3711f791` |
| Candidate | `e32425ff21861f15e52e27756a25d2279f1d3491` | `8a7d695af205166e6ee2539a085d717a4abcbd52` |

Root's publication receipt supplies the remote candidate identity. Its expected tree independently matches local immutable source port `5dc9bef8ec10e040da5c58fe7bfc37ef97d256f5`. CI checks exact public HEAD/tree, direct parentage, cleanliness, and eighteen critical files in each role before compiling. The candidate inherits the exact original `usage.rs` blob from `4d754d26e6f6eca4413bed81aa8cdef7223c5d93`, retaining the per-table Arc and exact post-image publication. This is not the separate Arc-owner removal experiment. Later PR changes do not broaden the d349 source scope.

The common physical/layout/restore test file already exists identically in d349. No empty common commit, new product test, or old CI outcome is substituted for this pair's actual gates. Historical run `48807645961` and the Zero-generation experiments remain separate evidence.

## Minimal derivation from the current Zero-generation CI kit

The source baseline is `recovery/current-zero-native-ci-r1`, receipt SHA-256 `29087071c414078989cef1cb9b0cd61a9b686e0a314cbe690fdd79cdd2e5f8e6`. Its corrected helper publication is `1dc62300c504b157e7f0d74f23d38e24f5cb9207`; the earlier helper publication failed before compilation because its pinned workflow copy was missing. This kit includes the workflow both as a helper-relative pinned member and as the file root must install under `.github/workflows`.

The ordinary and capability Rust drivers, both timing runners and summaries, owning-process supervisor, offline analyzer, and restored-input provenance are byte-identical to that baseline. Normal build code changes only its descriptive builder label. The entire CI scheduling/build/workload/cleanup main body changes only its descriptive schema label. Product refs, critical-file identity contract, common-oracle verification, layout stdout capture, workflow identity/path labels, and explanatory metadata are the scoped changes.

The existing complete test invocation adds `--show-output` and records the same argv that is actually executed. This retains successful test stdout without adding, filtering, or repeating any test. Test elapsed timing still starts after receipt preparation. No benchmark command, profile, workload, operation denominator, histogram rule, order, CPU policy, or owned-process supervision changes.

## Four complete correctness gates

The original serial helper builds and executes the complete Native library suite in this order:

1. Parent, default features plus fixed-clock.
2. Candidate, default features plus fixed-clock.
3. Parent, all features.
4. Candidate, all features.

The existing O0/debug0/CGU256, assertions-enabled, overflow-checks-enabled correctness profile is retained. Every selected test artifact must be actual, fresh (`fresh=false`), and have the exact recorded source/profile/features. The complete list and actual run roster must agree, all listed tests must be accounted for, and parent/candidate lists must be byte-identical. No whole-suite pass count is predicted before compilation.

Both configurations enable persistence: fixed-clock depends on persistence, and all-features includes it directly. Consequently **all six accounting tests must be listed, actually executed, and `ok` in each of the four gates**:

- `byte_memory::table::memory_tests::publication_accounting_matches_physical_tables_after_guard_exits`
- `byte_memory::table::memory_tests::publication_accounting_covers_exclusive_restore_and_rejection`
- `byte_memory::table::memory_tests::publication_accounting_records_and_bounds_owner_layout`
- `byte_memory::table::memory_tests::owned_capacity_and_payload_follow_layouts_growth_expiry_and_reclaim`
- `byte_memory::table::memory_tests::access_words_survive_rehash_layout_moves_and_respect_lrm_and_no_touch`
- `byte_memory::table::memory_tests::deferred_purge_runs_after_transaction_guards_and_sampling_keeps_metadata`

The restore test alone additionally requires persistence; five would compile in a no-persistence configuration, but this four-gate plan contains no such configuration. An absent test cannot be counted as passed. The previous Zero seven-test/zero-default logic is removed.

The layout verifier requires exactly one stdout section belonging to the named layout test, exactly one `ACCOUNTING_LAYOUT` JSON row in that section, all ten exact positive integer fields, and the existing owner/shard non-growth bounds. It retains the actual values for each role and configuration plus the complete raw logs. An unrelated global log line cannot satisfy the layout requirement. No actual layout result is assumed in advance.

All three existing ACK tests must also actually run and pass in every gate:

- `commit::tests::concurrent_acknowledgements_survive_process_kill`
- `journal::tests::acknowledged_frames_survive_process_kill`
- `durable::renewal_tests::acknowledged_renewal_and_field_survive_sigkill_after_initial_deadline`

The two real subprocess entrypoint helpers remain the only expected ignored tests. Their real parent ACK tests remain required. Raw logs, actual profiles/features, copied test ELFs, and gzip roundtrip receipts are preserved. The existing archive policy runs after all test processes are quiescent.

## Four normal Native O3 builds

The same physical source path is checked out serially for parent/candidate default and parent/candidate full builds. Each core/LinuxIO producer must be fresh. Actual verbose rustc invocations, normal Cargo artifacts, and the exact normal libraries used to link the drivers are retained and rechecked after linking.

| Arm | Requested flags | Required actual core feature array |
| --- | --- | --- |
| Default | `--features fixed-clock` | default, fixed-clock, persistence, probabilistic, replication, timeseries, vector |
| Full | `--no-default-features --features fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector` | fixed-clock, json, key-watch, persistence, probabilistic, replication, search, timeseries, vector |

The full array matches the first-party features of d349's full-service Native dependency. These are standalone Native normal builds: they do not compile the service or prove equivalence of the service's transitive dependency variants. The manifest continues to state `standalone_native_build=true` and `service_dependency_closure_proven=false`. Default/full comparisons stay separate; no feature marker is removed for analysis.

Rust 1.100 exact commit `0ef1bc386059596dada8fb65b50425aab2ea637a`, the checked-in release O3/ThinLTO/debug1/CGU1 profile, and driver O3/ThinLTO/debug1/CGU1 remain fixed. The existing service-CGU128 configuration argument remains unused because no service is built. There is no target-CPU specialization or test-library substitution in the normal performance builds.

## Unchanged complete 324-cell initial panel

The panel is inherited without reducing cases:

- 162 ordinary Memory cells: default/full × nine workloads × parent/candidate/parent-A/A × three blocks.
- 162 full-feature capability Memory cells: nine contexts × SET/HASH50 × the same three roles × three blocks.
- Ordinary workloads: GET, SET, failed NX, HASH50, mixed20, mixed50, push, queue8, queue8192.
- Contexts: none, LRU, LFU, LRM, 64 real unrelated WATCH tokens, a real observer, matching Search, nonmatching Search, and nonmatching Search after a real query.
- Each cell retains 64 active/resident keys, 32-byte values, 8-byte keys, 256 shards, 1,500 ms, minimum 1,000 batches, seed 158, and three interleaved blocks. Scalar pipeline 16, queue contracts, and batch-P99 semantics remain unchanged.

`p0` and `p1` are hard-linked aliases of the exact same parent ELF; `c0` is the candidate. Alias names have equal lengths. The original driver validates timed replies and final state. All histograms and numeric process samples are retained; capability controls retain their real activation and projection checks. The unchanged analyzer reports both-parent and A/A contrasts, throughput, CPU per operation, batch P99, RSS, and PSS, including adverse blocks.

All builds and large-file hashes/archiving finish before timed cells. The job requires at least four allowed logical CPUs, uses the first half for Native, reserves the last as the unused client mask, and records actual topology. It claims no whole-host exclusivity. Three blocks or a favorable median cannot automatically accept the product change. The predeclared 4,096-key, wide-value, resident-million-key, Write, and Sync stages remain unexecuted future stages; this job does not silently expand or shrink the initial panel.

## Publication and failure preservation

Root must publish the runtime members under `tools/research/pr158_current_accounting_native_ci_r1`, including **the workflow file beside `ci.py`**, and install the same bytes of `pr158-current-accounting-native-ci-r1.yml` into `.github/workflows`. The workflow checks out the exact candidate at depth two, installs the exact compiler, then runs the fixed serial flow. Ubuntu 24.04, the 90-minute job limit, 70-minute internal deadline, and always-upload of `native-results` remain unchanged.

The byte-identical owned-process supervisor does not signal a reaped leader's old process-group number. Unknown cleanup prevents evidence hashing/archiving; quiescent failures preserve all raw state. No product, compiler, test suite, workload, or CI entry point has been run while preparing this source packet. Static identity/syntax checks and independent source review are preparation evidence only.
