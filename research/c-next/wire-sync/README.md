# C-next Sync wire investigation

Use the original ce9613752e4dcde5eaca050302e612e53300a7e2 service and Stage 83 receipts. Three bounded experiments completed. The receive ablation carries no production change recommendation.

| Question | Evidence | Decision |
|---|---|---|
| Why is the candidate's four-connection 4KiB Sync replacement throughput roughly half of the pinned AOF always services? | With the same 768 checked writes, the original inline service made 768 real sync calls in each of three rounds. Redis 8.12.0 made 394/385/384, Valkey 9.2.1 made 384/387/388. In single-caller controls all three made 768. Physical sync calls accounted for 98–99% of each four-caller wall interval. | Most of this specific wall gap is consistent with different numbers of physical barriers. Same output ACK success does not establish equal admission, pre-sync visibility, or failure-suffix semantics. |
| Where is the long TCP GET Pipeline32 batch time? | Same-clock send, epoll ready, receive, send and client decode boundaries matched 4,093–4,095 of 4,096 batches in each of six traced processes. The largest interval was before observed epoll readiness or after server send completion in 48 of the 72 largest matched samples. | The trace localizes observed time, but has no producer admission queue, engine-only timestamps or scheduler attribution. It cannot identify a common first overload event or replace the qualified Stage 83 P99.9. |
| Does eliminating repeated initialization of receive memory improve the result? | Same-ELF arms remove the 16 KiB-ish zero fill before receiving into spare capacity. Small P32 untimed throughput paired 1.009×. Separate per-batch timing yields service CPU/op 0.959×, P99.9 0.872× with range 0.584–1.182×. The untimed single-caller 64B cell has 0.974× throughput and 1.013× service CPU/op. | The removed writes are real; the benefit is observer/workload dependent. Preserve the candidate's safe standard-library path. |

The exact per-process metrics, closed-loop TCP qualification, fully populated latency sample counts, paired ranges, combined RSS/PSS and lifecycle CPU are in SUMMARY.md and the three compact JSONL files. No trace or syscall instrumentation ran on the normal same-ELF timing panel. The timing probe's synchronization wall spans also contain any process descheduling inside the syscall. ELF identity changed for the study build, so the amputation is only reuse versus zero within that ELF and does not replace the service baseline comparison.

## Source path and contract

The original candidate's single reactor dispatches each admitted successful replacement through Engine::put and DurableStore::insert. Committer::append can naturally group independently admitted native callers. Inline service has only one such executing call at a time. Journal::append_batch writes each original frame and calls File::sync_data before successful publication. The probe counted two Nazo WAL writes per command and the exact successful stable-storage requests. Previous writev/queue/group-commit controls are not repeated.

On the official pinned references, beforeSleep flushes accumulated AOF records before pending reply writes. The real call counts confirm batching across independent clients in this workload. See Redis source at 215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/server.c:2100,2148 and Valkey at d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/server.c:2066,2086. Their corresponding aof.c always-mode branches issue the data synchronization. AOF successful sync-before-reply alone has a narrower contract than the candidate's sync-before-publish and first-failure suffix behavior.

The receive study patch changes only the service socket destination. Both paths ask recv to fill the same bounded byte range. The spare-capacity path updates Vec's logical length only on kernel success, by exactly the number of bytes initialized before the syscall returned. Failed/zero/partial reads, parser bounds, compaction, connection order and poison contracts remain original. Stable Rust 1.100.0 rejects the tested BorrowedBuf/read_buf APIs; therefore this patch's raw spare-capacity FFI footprint matters when evaluating adoption.

The receiver passed new near-maximum fragmented binary key/value, stale-tail/reuse, length refusal, EOF and reopen checks in both study arms. The reuse arm also passed two service unit tests, four TCP integration tests, all 26 Linux admission controls, and both real-success-then-EIO first-command/suffix recovery controls. The original write/publish code and all journal inputs were untouched.

## Reproduce

Use the cnb-igu environment and byte-exact Stage 83 files under /workspace/nazo-stage83-sync. Those files, official builds, placement, package hashes and ELF builds are described by the Stage 83 Sync report. Stage 83 copied read seeds repeat the same population in both arms. Neither the seeds nor binaries are a tracked artifact. The working directory for this panel is a sibling /workspace/nazo-next-sync with an empty data and attempts directory. Run files in the directory of this report.

~~~sh
BASE=/workspace/nazo-stage83-sync
A=/workspace/nazo-next-sync
mkdir -p "$A/data" "$A/attempts"
git -C "$BASE/repo" worktree add --detach "$A/source" ce9613752e4dcde5eaca050302e612e53300a7e2
git -C "$BASE/repo" worktree add --detach "$A/static" d7277dd69e06aa0a63a5c1ddb7aa4e4d6e60fd6a
# Copy probe.c, make-study.py, sync-next.py, fragment-proof.py, summarize-next.py into $A.
cd "$A"
gcc -O2 -Wall -Wextra -Werror -shared -fPIC probe.c -o probe.so
gcc -O2 -Wall -shared -fPIC static/research/75-service/round80/barrier80.c -o barrier.so
cd "$A/source"
python3 tools/source_manifest.py check
python3 "$A/make-study.py"
rustfmt +1.100.0 --edition 2024 --config skip_children=true crates/nazo-state-server/src/main.rs
git diff -- crates/nazo-state-server/src/main.rs > "$A/receive-study.patch"
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 build --release --locked --offline -p nazo-state-server
cd "$A"
for kind in count trace ablate; do
    python3 sync-next.py plan --which "$kind" --plan "$kind-plan.json"
done
# These controllers may be launched concurrently. Each process takes the same lock internally.
for kind in count trace ablate; do
    python3 sync-next.py run --plan "$kind-plan.json" --output "$kind.jsonl"
done
python3 fragment-proof.py > fragment-proof.json
python3 summarize-next.py > SUMMARY.md
cd "$A/source"
NAZO_SYNC_RX=uninit cargo +1.100.0 test --release --locked --offline -p nazo-state-server
NAZO_SYNC_RX=uninit python3 crates/nazo-state-server/tests/linux/admission.py target/release/nazo-state-server
NAZO_SYNC_RX=uninit python3 docs/convergence/integration-evidence/verify_suffix.py target/release/nazo-state-server "$A/barrier.so" "$A/static/research/75-service" --core 253
~~~

Use one controlled worktree per reproduction. The variant is selected by NAZO_SYNC_RX=uninit at connection admission, outside the per-command hot path. The preload probe forwards the tracked operations to Linux syscalls and records memory-mapped bounded counters. It is installed only for count/trace. Count/control files retain compact numerical receipts only. Host exclusivity and the mechanism of unobserved scheduling intervals remain unknown.

