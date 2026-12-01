# Real Redis and Valkey CLI pipe acceptance

This independent panel freezes ce9613752e4dcde5eaca050302e612e53300a7e2 and 0d1eb1797eabfb53162427b5aeb8112b48b63e57. It reuses the approach of V's d02ac927bea04eebe357ad19509e86f1eb23b957 official_clients.py. The candidate is the exact source archive commit, with an unchanged Cargo.lock. Frozen and candidate are release builds on the same Linux x86_64 guest with Rust 1.100.0, Edition 2024. Both official cli/server pairs are from Stage 83's locked source builds. Their actual ELF hashes are in environment.txt.

## Official clients

Both official sources prefix the final randomized ECHO frame with CRLF when stdin reaches EOF. This is Redis 8.12.0 src/redis-cli.c:9735–9751 at 215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2 and Valkey 9.2.1 src/valkey-cli.c:9099–9115 at d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef.

| CLI | Server | Modes | Three commands | Empty input | Binary SET PX + GET | Final counter |
|---|---|---|---|---|---|---:|
| Redis 8.12.0 | Frozen Nazo | Memory / Sync | exit 1, protocol error | exit 1 | exit 1 | 12 |
| Valkey 9.2.1 | Frozen Nazo | Memory / Sync | exit 1, protocol error | exit 1 | exit 1 | 12 |
| Redis 8.12.0 | Candidate Nazo | Memory / Sync | exit 0, errors 0, replies 3 | exit 0, errors 0, replies 0 | exit 0, errors 0, replies 2 | 12 |
| Valkey 9.2.1 | Candidate Nazo | Memory / Sync | exit 0, errors 0, replies 3 | exit 0, errors 0, replies 0 | exit 0, errors 0, replies 2 | 12 |
| Redis 8.12.0 | Redis 8.12.0 | Memory | exit 0, errors 0, replies 3 | exit 0, errors 0, replies 0 | exit 0, errors 0, replies 2 | 12 |
| Valkey 9.2.1 | Valkey 9.2.1 | Memory | exit 0, errors 0, replies 3 | exit 0, errors 0, replies 0 | exit 0, errors 0, replies 2 | 12 |

All rows check the exact binary ordinary workflow and the actual final counter using the corresponding CLI. Frozen failure occurs after the three user commands execute. The CLI emits ERR Protocol error: expected multibulk command and exits before printing final counters. Those counts remain null in the raw negative controls. The candidate correctly excludes its echoed sentinel from replies. The Sync rows verify binary payload, value 12, deleted-key absence and a live, non-reset TTL with the same CLI after opening a new owned process on the original directory.

## Framing and failure controls

Memory and Sync each pass eight explicit socket split boundaries, including a standalone CR, the array/bulk header terminators and a CRLF inside a binary body. Four malformed frames return an error and EOF with the sent suffix unexecuted. Single sends of 4,097 and 32,769 separators reach the following exact ECHO and another peer's valid PING. This checks progress across the source's 64-frame budget and the 16KiB receive size. It does not measure an exclusive reactor turn or claim a fairness bound. Full and partial-CR half-close cases drain only complete replies, reach EOF and preserve the Sync prefix on reopen. A peer left after one CR receives EOF after 10.048 s Memory / 10.049 s Sync, and an independent PING completes during the stall and after closure.

Both first-failure controls use a single write containing leading and interleaved empty lines, the first command, its suffix, and the sentinel. The inherited d7277dd6 interposer performs actual fdatasync successfully and then reports EIO. Each process emits a single MISCONF and EOF, with one real sync and one complete WAL frame. SIGKILL/reopen sees the uncertain first frame, with no second increment or independent suffix key. This does not simulate a storage device outage.

## Unchanged command differences

Frozen/candidate Memory and Sync are byte-identical at each recorded command response and postcondition in this matrix, except naturally varying positive TTLs reduced to the same expiry state. Redis and Valkey refer to the pinned official versions above. These are separate known command-semantics issues and the fixture only examines the tested argument forms.

| Case | Both Nazo versions | Redis 8.12.0 | Valkey 9.2.1 |
|---|---|---|---|
| SET with two PX options | syntax error, key absent | OK, value with TTL | OK, value with TTL |
| GETEX on a live key with two PX options | syntax error | original value, TTL remains | original value, TTL remains |
| GETEX on a live key with PERSIST twice | syntax error, existing TTL remains | original value, TTL removed | original value, TTL removed |
| GETEX on a missing key with PERSIST twice | syntax error | nil | nil |
| GETEX on a missing key with unknown option | syntax error | syntax error | syntax error |
| GETEX on a missing key with PX no | integer error | nil | integer error |
| GETEX on a missing key with PX and no value | syntax error | syntax error | syntax error |
| GETEX on a present key with PX no | integer error | integer error | integer error |

## Reproduction

Run on cnb-igu with /workspace/nazo-stage83-sync containing the already built official pair and frozen candidate. Stage 83 build receipt hashes and the exact compiler/environment are recorded alongside the ELF receipts. Use the same cgroup and guest placement, or adjust CORE and CLIENT before running. Guest logical CPUs 253/254 were used for servers and driver. The owned processes bind loopback only and each case takes the shared timing lock. Keep outputs in a new directory on reproduction.

~~~sh
# From a checkout with the fixed commit:
git archive --format=tar --output=frozen-source.tar 0d1eb1797eabfb53162427b5aeb8112b48b63e57 \
    Cargo.toml Cargo.lock rust-toolchain.toml README.md src crates
# On the guest, use /workspace/nazo-cli-pipe-20801 as the script/receipt root.
mkdir -p source out
git get-tar-commit-id < frozen-source.tar
tar -xf frozen-source.tar -C source
(cd source && cargo +1.100.0 build --release --locked --offline -p nazo-state-server)
python3 official-pipe.py --output official-pipe.json
python3 service-controls.py semantics --output semantics.json
python3 service-controls.py durable-failure --output eio.json
python3 service-controls.py framing --output framing.json
~~~

The durable control reuses /workspace/nazo-next-sync/barrier.so built from the d7277dd6 research/75-service/round80/barrier80.c. The fixture has no scheduling or performance target. Full compact observations are retained in the four JSON files. No server/CLI binary, payload archive or complete diagnostic log is included.

