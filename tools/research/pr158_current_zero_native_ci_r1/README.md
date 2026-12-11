# Current7b Zero-generation Native paired CI, revision 1

## Exact product pair and scope

This is a new, source-only adaptation of the reviewed Native Totals CI kit. It
contains no product patch, previously measured result, or performance acceptance.
Only root executes/publishes it.

| Role | Published commit | Tree |
| --- | --- | --- |
| parent/common | 6d121a9a23a6c22a926ab6d45cfc436f032bd1bb | 8ba09644135ce7c8bff7fb26f55d60eeed505518 |
| candidate | a5cebd9d8f07ab8cdb3577bcfa6aedb56d7042a4 | f20f3beb4e219856400da9832c4a5996d11142c6 |

Both derive from current source7b434a55b2d6718453ed5857234efed7c9eda8cb.
The parent/candidate tree IDs independently match local immutable content
revisionsd9799c366735f9db289adb74344092511b505774 and
a525f6571da488ecf9d4197bd84994fbfe252e11. Root supplied the remote commit IDs;
actual CI must prove the checkout head/tree, direct ancestry, cleanliness and
thirteen critical files per role before compiling. Later d349 service changes
do not broaden this experiment's source scope; no latest-head integration is
claimed.

The normal builder is intentionally **Native-only**. The `full` arm has the same
first-party feature array as 7b's full-service Native dependency, but this is not
a full-service build and does not assert that transitive Cargo dependency
variants equal the separately built normal service closure. Its manifest states
`standalone_native_build=true` and `service_dependency_closure_proven=false`.

## Narrow changes from the reviewed Totals kit

The owning-process supervisor, actual test execution helper, offline analyzer,
ordinary Rust driver, capability Rust driver, both timing runners and summaries
are byte-identical to the independently reviewed Totals kit. Only source pins,
first-party feature selection, seven-common-oracle verification, version labels,
workflow product refs and explanatory plan/README change. No workload, timing
loop, operation denominator, histogram rule, affinity policy or source algorithm
is changed here. The exact source diff and static proof accompany this packet.

Normal first-party feature arrays are:

| Arm | Requested Cargo flags | Required actual Native artifact features |
| --- | --- | --- |
| default | --features fixed-clock | default, fixed-clock, persistence, probabilistic, replication, timeseries, vector |
| full | --no-default-features --features fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector | fixed-clock, json, key-watch, persistence, probabilistic, replication, search, timeseries, vector |

No marker is removed by the analyzer. Default and full source-effect contrasts
remain separate. `full` does not include the Native `default` marker; it explicitly
includes replication. Those details must be observed in actual Cargo artifacts,
not inferred after a successful benchmark. The service CGU128 configuration
argument is retained from the previous Native helper, but it is not exercised
because no service crate is built.

## Four actual correctness gates

The original helper builds and runs the complete Native library suite, separately
for parent/candidate default+fixed-clock and parent/candidate all-features. O0,
assertions enabled, overflow checks enabled, debug0 and CGU256 remain the existing
correctness profile. The actual selected test artifact must be fresh=false and
its entire list/run roster must match; parent/candidate lists must be identical.
No expected whole-suite pass count is invented before compilation.

The seven meaningful common oracles are:

- byte_memory::singleton_routing_tests::singleton_replacement_preserves_physical_metadata_and_global_usage
- byte_memory::singleton_routing_tests::singleton_replacement_retains_access_watch_observer_and_index_epochs
- byte_memory::singleton_routing_tests::singleton_publication_unwind_precedes_value_change_for_active_listeners
- byte_memory::singleton_routing_tests::singleton_timed_input_and_plain_replacement_keep_real_alarm_retirement
- native::search::order::tests::singleton_schema_activation_and_indexed_replacement_keep_atomic_projections
- native::search::order::tests::singleton_catalog_publication_and_invalid_catalog_rejection_keep_original_route
- native::search::order::tests::singleton_metadata_before_catalog_retains_moved_document_ownership

The ByteMemory test module is cfg(all(test,feature="search")). The Search module
itself requires Search; its order test module additionally requires persistence.
Consequently **default-fixed compiles zero of these seven tests**: verification
requires explicit absence and records common_expected=0/common_passed=0 with all
seven names in common_not_compiled. It must not report seven default passes.
**All-features must actually run and pass all seven**, including the new
metadata-before-catalog moved-document/FD boundary. Common test file bytes match
between the two product roles.

The expected all-features Native artifact array is: default,fixed-clock,json,
key-watch,persistence,postcard-codec,probabilistic,replication,search,sharded-bytes,
timeseries,vector. The three existing ACK/kill tests must run successfully in all
four gates:

- commit::tests::concurrent_acknowledgements_survive_process_kill
- journal::tests::acknowledged_frames_survive_process_kill
- durable::renewal_tests::acknowledged_renewal_and_field_survive_sigkill_after_initial_deadline

The two real child helpers remain explicitly ignored. Nothing substitutes a
filtered selection for the complete library gates. Exact test ELFs, logs, actual
profiles/features and copied-ELF gzip roundtrip receipts are preserved.

## Four normal O3 builds and unchanged324-cell first-stage panel

After correctness, the same physical source path is checked out serially to
parent/candidate for both default/full normal builds. Fresh core and LinuxIO
producers, actual rustc verbose invocations and exact normal-library identities
are required. Root's full-service7b build is separate evidence.

Rust1.100 exact compiler commit0ef1bc386059596dada8fb65b50425aab2ea637a,
checked-in release O3/ThinLTO/debug1/CGU1 and the unchanged driver O3/ThinLTO/debug1/
CGU1 remain required. There is no target-cpu specialization, test-rlib performance
substitution, unsafe code, storage format change, or persistence contract change.

The first-stage panel is identical to Totals:

- 162ordinary Memory cells: default/full ×9workloads ×p0/c0/p1 ×3blocks.
- 162full capability Memory cells:9contexts ×SET/HASH50 ×p0/c0/p1 ×3blocks.
- Ordinary workloads:GET,SET,failed NX,HASH50,mixed20,mixed50,push,queue8,queue8192.
- Contexts:none,LRU,LFU,LRM,real64unrelated WATCH tokens,real observer,matching
  Search,nonmatching Search,and nonmatching Search after a real query.
- p0 and p1 are hard-linked aliases of the exact same parent ELF; c0 is the
  candidate. Role names and paths have equal lengths. Same-source binary repeats
  remain explicitly identified, not described as another source treatment.
- Each cell retains64active/resident keys,32-byte values,8-byte keys,256shards,
  1500ms,minimum1000batches,seed158,three interleaved blocks. Scalar pipeline16,
  inherited push/queue contracts and batch-P99 semantics are unchanged.

The runtime requires at least four allowed logical CPUs, takes the first half
for Native and keeps the final logical CPU as the unused client mask. Actual CPU
topology and masks are recorded. The coordinator's scheduling and shared-host
limits remain explicit; no whole-host exclusivity is claimed. All builds and
archiving finish before timed panels. No local workload runs while preparing
this packet.

The original driver checks every timed reply and final state. All histograms and
numeric process before/after samples are retained. Capability post-checks validate
real observer/WATCH/access activation and every source-key/index projection.
The analyzer retains all paired block ratios, throughput, CPU/operation, batch
P99,RSS,PSS and both-parent/AA comparisons. Three blocks or a positive median
never produce automated acceptance. Later4096keys,wide values,resident1M and
Write/Sync stages remain declared but unexecuted, pending a concrete decision;
this job does not silently widen the324-cell first stage.

## Workflow and failure preservation

Publish these sources under tools/research/pr158_current_zero_native_ci_r1 and
install pr158-current-zero-native-ci-r1.yml into .github/workflows on the root's
research branch. The workflow checks out exact candidate with depth2, installs
Rust1.100, then runs the unchanged serial ownership pattern. It uses90minutes
job timeout and70minutes internal deadline, with always-upload of retained
native-results.

The same owned process-group supervisor is inherited byte-for-byte. It never
signals a reaped leader's old group number; uncertain cleanup stops artifact
hashing/archive and preserves only the failure receipt. Normal failures retain
the full quiescent evidence. No process scan, unknown-owner kill, lock bypass,
new permission path or remote publication is part of preparing this helper.

Two static source-location mistakes while preparing the packet are documented
in preparation-notes.json. They were failed git-show reads, not compile/test or
product failures. This packet is source-only; root review and actual CI outcomes
are still required.
