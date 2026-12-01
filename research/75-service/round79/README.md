# C / #75 / Round 79 — correctness first

Parent b795f195 retains 49d1cd59 service and core sources byte-for-byte. This commit fixes F 6c467239's four findings; it does not apply the round78 worker-pool patch. af3f425 remains the production reference; no main merge.

## Changes and boundaries

- Absolute expiry uses one reversible wall/monotonic mapping, shared by protocol conversion, journal encoding and reopen. Equal EXPIREAT/PEXPIREAT GT/LT returns 0; adjacent deadlines remain distinguishable. No tolerance window. Optional core feature `fixed-clock` and constructor `open_with_shards_and_clock` leave the journal format unchanged. The default constructor retains its prior policy; default Store reads have no new fields/checks. Service TTL remains monotonic during a process lifetime. **Wall-clock steps during that lifetime are not followed; full Redis clock-step compatibility is not claimed.** Reopen samples current wall time. Old journals remain readable, but historical submillisecond mapping error cannot be reconstructed into the original client timestamp.
- EXISTS deduplicates arguments with multiplicities. One distinct key is read once. Multiple distinct keys use an all-Keep public transaction: all shard locks, one Instant, no encoding or sync. The protocol limit is 63 keys. This has transaction/key-copy costs; it is not presented as a performance optimization.
- SET GET/GETSET/GETEX check reply size before choosing a mutation. GETDEL checks size before ownership transfer; the two-call preflight is valid only under this baseline's single executing thread. It adds a lookup. Native values over 512 KiB remain readable by native clients; mutating service commands that cannot return the value reject without mutation. DEL and SET without GET need no oversized reply and retain their normal semantics.
- Linux pending-connection network errors retry within the existing 16-attempt accept budget. Resource pressure closes only the new client, returns its slot and disables listener readiness for the existing 50 ms maintenance interval. Existing peers continue. Per-peer epoll update resource failure closes that peer. Invalid listener/epoll/programming errors remain fatal. Poll study mode follows the same accept policy.

Linux source of error classification: [accept(2)](https://man7.org/linux/man-pages/man2/accept.2.html), [epoll_ctl(2)](https://man7.org/linux/man-pages/man2/epoll_ctl.2.html). Fault injection targets owned child processes; no host resource exhaustion.

## New evidence

`evidence/regression-a.jsonl`: 18 successful records. Per Memory/Sync: 288 exact/equal/adjacent deadline cases, 1,200 distinct-key EXISTS queries, 40 duplicate queries; four exact comparisons after Sync reopen. Seven oversized-value mutations rejected with unchanged native value, exact deadline and all journal bytes. Thirteen accept errno cases plus ENOSPC/ENOMEM on epoll ADD preserve existing PING and allow connection-slot reuse.

`evidence/f-probe-a.json`: F's unchanged real-client probe at 6c467239, run against this build and pinned Redis 8.12.0/Valkey 9.2.1. All 96 equality checks per engine return no false acceptance. Nazo binary/empty values, fragmented input, 140-command half-close, MULTI/WATCH/QUIT suffix suppression and expiry/PERSIST pass; Sync reopens correctly.

Two deterministic service unit tests retain F's scheduling-gap counterexample: duplicate EXISTS performs one native read and returns 2 despite expiry before the wrapper returns; distinct keys use one transaction. Core default, persistence and fixed-clock suites pass; exact counts, compiler, CPU/cgroup/filesystem and service ELF SHA-256 are in `evidence/receipt-a.json`. The tests establish the stated cases, not exhaustive protocol or crash proof. No historical full performance panel was repeated.

## Reproduce

Linux, Rust 1.100.0 / Edition 2024; Cargo.lock retained:
```sh
cargo +1.100.0 test --locked
cargo +1.100.0 test --locked --features persistence
cargo +1.100.0 test --locked --features fixed-clock
cargo +1.100.0 test --locked --manifest-path research/75-service/Cargo.toml --bin nazo-service-research
cargo +1.100.0 build --locked --release --manifest-path research/75-service/Cargo.toml --bin nazo-service-research
cargo +1.100.0 build --locked --release --features study --manifest-path research/75-service/Cargo.toml --bin native79
cd research/75-service/round79
gcc -shared -fPIC -O2 inject79.c -ldl -o /tmp/inject79.so
flock /tmp/nazo-state-round5-timing.lock python3 regress79.py \
 --binary ../target/release/nazo-service-research --fixture ../target/release/native79 \
 --preload /tmp/inject79.so --core 361 --client 362 --output /tmp/regression79.jsonl
```
Pass absolute executable paths to Python (resolve relative paths before invoking). CPU IDs are site A's 361/362; choose allowed, distinct CPUs on another environment. Retrieve F's probe from its fixed commit and pass `--root`, `--candidate`, `--redis`, `--valkey`.

Inherited U 493461d4: connection/resource results are bounded by fixed workload; CPU process boundaries, complete/open delivery, queue/TCP phases and sample-count limits remain separate. Inherited S 583b0d22: dependent batching must retain original transaction records and generic recovery/lifecycle observations. This commit does not change those semantics. The next round studies batching separately.

