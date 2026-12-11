# Session G: private TS error-task allocation evidence

## Current state and scope

This study was **activated by session G root at 2026-12-11T18:12:52.459338+00:00** after the recorded independent execution and root runner reviews. The prepared source is remote commit `7333c1cecee4058b1a877498bd643eab20797a52`, tree `0681349759dbe190fcfb68b5ba554ce7d34955ec` (local same-tree `71773853`). The committed activation receipt records the checked-product ordinary CI and separate old caller-resource evidence. Both execution switches are now enabled; no product result is asserted at activation. The prior caller-thread resource study and its failure artifacts remain unchanged; this study does not rerun that panel. Ordinary CI excludes only the dedicated harness branch in addition to the existing old study exclusion, avoiding redundant builds of unchanged study-host product code. Product CI and the original private scope/gates remain as recorded.

The exact product pair is parent `7b434a55b2d6718453ed5857234efed7c9eda8cb` / tree `a3c943e2e5a95b24196718f14f611f824f8caddf` and candidate `0a457b40439fd92f8b18e8275fc6d7bb06031ebc` / tree `b41bcea0478c1f4f5d6b47a397b7eed027243897`, with candidate directly parented by 7b. Local f285 mapped to remote 0a with the same complete tree. The exact checked product ordinary CI run `48835111480` completed successfully with 16 successful jobs and two jobs skipped by the existing push rules; its actual log contains all 11 new binding tests as `ok`. The two small original receipts are retained here as an activation prerequisite, not as this new instrumented default-profile source/ELF proof. A's later integrated branch is a different source identity and does not replace this pair. The study branch starts at old research commit `7c6d34a2a6ebe1e12f362c3289da954a7e6b61e3`; its old runner/proofs remain byte-identical.

The new fixture runs four actual `TS.MGET` wrong-arity requests through the private dispatch queue and original executor. It observes construction, bind, four worker starts, their original callbacks, reply delivery, task/budget release, owner teardown and actual worker TID disappearance. The callback oracle is the genuine arity error. This is **private queue/executor startup and shutdown**, not a valid TS query, a network peer response, or complete cross-node first use. The explicit unused peer remains unused; no fake peer data is inserted. TWA's separate uninstrumented valid-query/TCP research addresses that broader boundary.

No throughput, CPU, P99, RSS/PSS, physical allocator peak, native thread stack, kernel resource, page residency or end-to-end acceptance follows from this instrumented facet. All sample and summary documents retain `candidate_accepted=false`.

## Frozen process plan

Linux x86_64, Rust **1.100.0**, the repository's unchanged default release profile: O3, ThinLTO, one codegen unit, debuginfo 1. The runner verifies the actual rustup compiler path/hash and the last effective server rustc codegen flags and exact cfg feature set. It retains every workspace rustc argv receipt, including dependency/core invocations; it does not infer those arguments from a printed Cargo command.

| Configuration | Exact service features | Independent processes |
| --- | --- | --- |
| timeseries-only | `timeseries` | 6 ledger tests per arm, then 4 paired private traces per arm: 20 total |
| full-service | `lua,json,search,replication,cluster,sentinel,vector,timeseries,probabilistic` | Same frozen plan: 20 total |

The four pair orders in each configuration are `parent,candidate`; `candidate,parent`; `parent,candidate`; `candidate,parent`. Each individual test starts a new process. All 12 ledger test processes in that configuration must pass before any private trace. Every one of the eight trace invocations is retained; normal test/audit failures cause no sample replacement, selection or retry. Build/identity failures stop the affected configuration and retain its incomplete prefix. There is no extrapolation between feature configurations.

Each test has a 90-second process deadline. The workflow job ceiling is 240 minutes and its explicit Git fetch step has a five-minute deadline. The inherited subprocess timeout terminates the direct child; it is not a process-group cleanup guarantee. A build failure prevents private trace collection. `always()` upload preserves ordinary failure prefixes when the runner remains available; a hard job/host termination can still prevent artifact upload. A ledger/trace capacity failure invalidates the evidence rather than truncating a successful sample. Frozen capacities are 131,072 live ledger slots and 32,768 raw event rows. The workload has exactly four private requests; these are not throughput samples. A completed job says that this declared private evidence was collected and checked, not that allocation savings or an optimization have been accepted. Every positive resource delta remains in the pair/phase report.

## Files and provenance

| File | Role |
| --- | --- |
| `first_use_meter_v2.rs` | Original-layout System forwarding, fixed pointer lineage ledger, complete initial inventory and raw event stream; six self-tests |
| `full_first_use_fixture_v2.rs` | Two worker gates, actual arity replies, budget/owner teardown, four real Linux TID exit checks; complete or abort record |
| `instrumented_bind_tests.rs` | Exact 0a common tests with only four allocator forwarding changes, the System import removal and a Linux include; original caller counters stay intact |
| `install_overlay.py` | Honest test-only overlay onto exact clean 7b/0a; preserves original production prefix and original manifest; arm-specific real receiver-layout helper |
| `verify_trace_v2.py` | Independent usize/bool/layout/lineage/event replay, every phase counter, fixed capacities and buffer lifetime, complete/abort handling and original stdout/stderr hashes |
| `verify_trace.py` | Preserved first verifier 0072; superseded before real data, with documented review counterexamples |
| `study.py` | Fresh exact builds, source/compiler/ELF proofs, bounded independent test processes, all raw records and pair/phase comparisons |
| `preflight.py` | Read-only identities/AST/forwarding checks and pure Python compiler/trace models; never builds or executes Rust |
| `contract.json` | Disabled activation state, exact commits/trees/profile, workload/order/limits, payload hashes and interpretation boundaries |
| `static-review-*.json`, `verifier-static-review-execution-v2.json` | Independent static component, scope and verifier review receipts; these are not type-check/runtime results |

The runner imports only the already reviewed proof functions from sibling `ts-bind-study-20261211/study.py` (SHA256 `cc843554c65f096ac144303e3d83de8f9768753055cd3f9eb9d841af36a6342e`) and uses its unchanged `rustc_receipt.py` (`4f5599753e0b63fd8d35a176170fe764392a387ca87867057e7369abc23fa610`). The inherited runner itself is not executed. New controller and payload hashes are in the contract.

The 0072 verifier review found shape/range checks, original epoch boundary, capacity arithmetic/lifetime and abort/input-binding gaps before any real data existed. Final v2 adds these guards, complete and abort model coverage, eighteen rejection cases and the peak-live-slot bound. Historical v1 components and the first synthetic receipt remain in the external G checkpoint; no failed product experiment is being rewritten. The v2 self-check receipt explicitly marks all its data as synthetic.

## Allocation accounting and remaining boundaries

The meter passes the original pointer/layout to System; it does not add allocator headers that would change size classes or alignment. It keeps birth epoch and observer classification per pointer. A free of preexisting storage cannot cancel a newly live object in the lineage account. Failed alloc/realloc calls remain events, successful realloc preserves origin, and preexisting growth/shrink is separately counted. A total live-byte difference is therefore not substituted for epoch-born live storage.

`product_new_live_bytes` and `product_new_peak_bytes` are historical field names meaning **epoch-born, non-observer storage in the whole instrumented test process**. They may include `FullFirstUseSource`, other private fixture objects, libtest activity and any other unsuppressed test-process work. They are not a call-stack classifier of pure production objects. The comparison is limited to the same declared private schedule in two exact source arms. No in-epoch product operation is suppressed to improve a count; observer gates and consumer buffers are allocated before the epoch and appear in its complete original inventory.

Metadata is reported explicitly: static Ledger storage (including its inline slot capacity and Vec handles), the independent lock, raw-event heap capacity, initial-inventory heap capacity and the per-initialized-thread observer TLS payload. The runner sums only the **known v2 non-TLS payload**. It also discloses the unchanged caller-counter TLS (`Cell<bool>` and `Cell<[usize;4]>`), whose total initialized-thread extent, ABI padding and runtime TLS allocation are not measured. Original observer gates and output buffers are preepoch inventory, not assigned to product storage. There is no claimed total instrumentation physical RSS from this subtotal.

The peak is a logical requested-byte peak in the instrumented ordering. Allocation bookkeeping serialization and deallocation bookkeeping can differ in timing from System's physical allocation/release. Worker TID disappearance proves that the observed threads exited, not that malloc or the kernel returned every physical page. Final epoch lineage residuals are all retained and are not automatically called leaks. The fixture waits beyond the budget's numerical zero, including relevant Arc release and all four real `/proc/self/task/TID` removals; it does not confuse a weak owner expiring or one atomic counter becoming zero with completed thread teardown.

## Build/source proof and raw artifacts

Both arms build at the same absolute source and target paths. Before overlay, the clean original Git bytes, exact HEAD/tree and unchanged original source manifest are checked. After the declared test-only overlay, all tracked and untracked source paths, including ignored untracked files, are hashed before compilation and after the test interval. The original manifest is never relabeled as validating the dirty test overlay. Source/target moves are explicit receipts.

The actual Cargo-reported test ELF must have ELF magic. Its full body is retained under `elf/<sha256>`, with Cargo artifact and actual rustc receipts. The actual compiler receipt cwd and source argument must bind the frozen workspace/service source; Cargo target source/manifest, rustc output directory and extra-filename, Cargo executable/file list and declared target root must agree. Cargo's observed `release/build/.../out` layout is supported without assuming a `deps` directory. A byte-identical copy runs from a common runtime path, and its hash is checked before and after each test. Actual test names are checked in the compiled test roster before the exact invocations.

The artifact includes original stdout/stderr and process completion metadata for all test invocations, every complete or abort JSON record, full baseline inventory and all events, independently recomputed phase/final counters, raw epoch residuals, every pair/phase signed difference, actual layouts and metadata declarations, source manifests/receipts, compiler argv and retained ELF bodies. A job or source-integrity failure preserves the prefix; no missing sample becomes a zero or an inferred pass. The artifact remains the original CI evidence and is not rearchived.

Local preparation uses a sparse checkout. Its manifest update preserves all inherited manifest entries and metadata and adds only the declared new research/workflow files. A complete original manifest pass is deferred to the full CI checkout; no local sparse-tree check is described as full-source validation.

## Exact execution and audit commands

Preparation, with a new external receipt path:

```sh
python3 research/pr158-session-g/ts-bind-allocation-study-20261211/preflight.py   --repo "$GITHUB_WORKSPACE"   --output "$RUNNER_TEMP/ts-bind-allocation-preflight-timeseries-only.json"
```

After root publishes a reviewed explicit activation commit, the workflow invokes:

```sh
python3 research/pr158-session-g/ts-bind-allocation-study-20261211/study.py   --repo "$GITHUB_WORKSPACE"   --output "$RUNNER_TEMP/pr158-session-g-ts-bind-allocation-timeseries-only"   --profile timeseries-only --execute
```

The other matrix job uses `--profile full-service` and a distinct output/work root. No private test environment variable is required. The actual main ELF invocation is:

```sh
/path/to/the/verified/test-elf   --exact timeseries_cluster::bind_tests::full_first_use_all_thread_allocation_lifecycle   --nocapture --test-threads=1 --color=never
```

The six exact independent ledger test names are listed in `contract.json`; each uses the same flags. The main test normally writes one `TS_BIND_ALL_THREADS { ... }` line to stdout. An unwinding incomplete fixture writes `TS_BIND_ALL_THREADS_ABORT { ... }` to stderr. Both streams are preserved unchanged and passed together:

```sh
python3 research/pr158-session-g/ts-bind-allocation-study-20261211/verify_trace_v2.py   --log /artifact/pairs/00/parent/stdout.log   --log /artifact/pairs/00/parent/stderr.log   --output /new/review/parent-pair-00.json
```

The verifier binds both inputs before parsing, including malformed/error-bit failures. A trace is usable only after the audit subprocess exits zero without timeout, even if it wrote a successful JSON before failing. A valid abort prefix can have verified arithmetic but is always `complete=false` and is never a passing trace execution. CLI outputs refuse existing files. The pure model command `verify_trace_v2.py --self-check --output /new/model.json` starts no product process.
