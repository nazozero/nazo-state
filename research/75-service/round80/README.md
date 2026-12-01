# C / #75 / Round 80 — ordered commands and durable decisions

**Retain b422cbb9 plus the admission follow-up fc14d56a. Do not promote a dependent-command commit-batch interface under the current contract.** This is a new engineering result, not a repeat of b795f195. The four first-priority fixes were independently committed and handed to F in [round79](../round79/README.md). F c89ac192 accepted the first three fixes and the tested admission range; fc14d56a completes its remaining error-classification finding with 11 actual controls. See [follow-up evidence](../round79/ADMISSION.md). Production reference remains af3f425; no main merge.

## What is actually necessary

Computing command B from A's private result need not itself wait for A's physical sync. Giving B's record durable effect is a different decision. The current service promises: storage error on A returns MISCONF and closes that connection; unadmitted suffix B must remain absent after reopen. Normal command errors may continue; uncertain A itself may recover. Holding replies back does not hold back recovery.

For two writes, the constraints are:

1. A's original record obtains a durable success decision before A publishes/ACKs.
2. The decision permitting B's durable effect depends on whether A crossed the failure boundary that would suppress B.
3. If A and B become recoverable together, a successful physical flush followed by reported EIO makes B recoverable even though the service must suppress B.
4. Success and this uncertain-failure execution have identical WAL bytes. Recovery cannot invent the missing decision.

This is **conditional on the current suffix/error contract**, not a theorem that every correct database needs one syscall per command. S c6fd3fb4 independently derived the semantic boundary and supplied models. C tested the physical and service paths below. A new contract admitting a bounded whole window as uncertain is not adopted here. A marker, retries, different failure reply or post-error repair would each need their own explicit semantic proof; none is treated as a free solution. Redis/Valkey's AOF event-loop batching is not an equivalent-error-contract control.

TTL is a second dependency: SET PX20 can expire during its own 50 ms storage wait. The actual following PERSIST then returns 0. Privately preparing a permanent after-image before that wait would change both results and recovery. This also applies to operations such as INCR that inherit an existing deadline.

## New controlled evidence

[journal80.rs](../src/bin/journal80.rs) compiles the **unchanged** repository journal implementation. Payloads are harvested from real successful RESP operations on the corrected service; each transaction retains its original checksum frame. The control compares serial append calls and one append_batch. It is a deliberately invalid negative control, not a new service candidate or a merged transaction.

[boundary80.py](boundary80.py) uses [barrier80.c](barrier80.c): every observed fdatasync invokes the actual kernel syscall. The error arm reports EIO only after that syscall returned success. No synthetic durability success, special device or large artifact is involved.

Each of two environments runs three repetitions for both INCR x; INCR x and independent SETs:
- serial success: 2 original records, 2 syncs;
- serial error: only the first record, 1 real sync;
- grouped success/error: 2 original records, 1 real sync, identical SHA-256 and the same recovered suffix;
- real corrected service: one sendall containing both commands, first MISCONF plus EOF, SIGKILL and actual reopen; only the first uncertain command survives.

The TTL crossing control also runs three times per environment. The remaining corrected-baseline held-sync/cold-read control and small paired deployment checks are in [TABLES.md](TABLES.md); raw per-round JSONL and receipts are under evidence. Invalid grouped arms have **no performance rank**. Source-level costs are separate: no new service workers, buffering or ordinary-memory mechanism is introduced. Journal frame overhead and original history are retained in every physical control.

## Decision and next minimum work

Keep the corrected service; the follow-up is handed to F separately. Preserve b795f195's independent-caller natural batching and pool saturation counterexamples; do not enlarge its worker pool. The current round supplies no correct reduction in same-connection write barriers, so it adds no production prepare/commit/publish/complete API.

An asynchronous durable completion mechanism could still improve independent read progress without reducing these ordered barriers. Its smallest useful scope would preserve per-connection admission, isolate blocking journal I/O from reactor work, keep reservations/buffers bounded, and make unrelated reads avoid waiting on an occupied generic executor. It must justify its resource and lifecycle costs with the inherited saturation counterexample. That is a separate engineering hypothesis, not a delivered implementation or an implied permission to weaken errors.

One additional measurable implementation cost is code size: ELF text grows from 521,932 to 1,525,536 bytes in site A. Symbols matching exists_n comprise 124 instances and 846,531 bytes. This directly exposes the cost of the 2..63-key const-generic dispatch; a future bounded dynamic read interface may eliminate this duplication. These symbols are not executed by the INCR/SET panels. No cache, scheduling or performance cause is inferred from their existence; see evidence/elf-a.json.

No claims are made about physical power loss, arbitrary wall-clock steps, new protocols, generic lifecycle speculation, full service parity, or a new complete performance matrix. Fixed-clock limits and GETDEL/EXISTS costs remain explicit in round79. Existing bounds/long-duration results are inherited, not re-executed. The timing binary is b422cbb9; it is not relabeled as a benchmark of the rebuilt admission follow-up. Round79's receipt attempted a cgroup-v2 path; the actual v1 quota (8 cores) and 16 GiB limit are recorded correctly in this round's receipts.

## Reproduce

Rust 1.100.0 / Edition 2024. Core sources equal b422cbb9; src/journal.rs equals af3f425. No need to build a modified engine candidate:
```sh
cargo +1.100.0 build --locked --release --manifest-path research/75-service/Cargo.toml --bin nazo-service-research
cargo +1.100.0 build --locked --release --features journal-study --manifest-path research/75-service/Cargo.toml --bin journal80
root=$(pwd)
cd research/75-service/round80
gcc -shared -fPIC -O2 barrier80.c -o /tmp/barrier80.so
flock /tmp/nazo-state-round5-timing.lock python3 boundary80.py \
 --binary "$root/research/75-service/target/release/nazo-service-research" \
 --journal "$root/research/75-service/target/release/journal80" \
 --preload /tmp/barrier80.so --core 361 --client 362 --output /tmp/boundary80.jsonl
python3 performance80.py --baseline /absolute/49d1cd59-service \
 --fixed "$root/research/75-service/target/release/nazo-service-research" \
 --preload /tmp/barrier80.so --core 361 --client 362 --cases same \
 --commands 100352 --rounds 3 --output /tmp/performance80.jsonl
gcc -shared -fPIC -O2 ../round78/gate.c -o /tmp/gate78.so
python3 cold80.py --candidate "$root/research/75-service/target/release/nazo-service-research" \
 --preload /tmp/gate78.so --core 361 --client 362 --output /tmp/cold80.jsonl
python3 summarize80.py
```
Site B uses allowed CPUs 253/254 and case independent; results are paired within each site, not pooled across unlike workloads. Inherited competitor versions remain Redis 8.12.0 / Valkey 9.2.1; their F expiry-control outputs are retained in round79, not used to equate AOF and current service failure semantics.

Complete build commands, ELF hashes and environment receipts accompany each site. Existing source paths and optional journal-study feature only provide the control binary; there is no further default-server implementation change beyond the independently committed admission follow-up. Historical SHA256SUMS files describe their pinned commits; verify this round's source manifest at this round's commit.

