# 20901 multi-key command and MGET service acceptance

The candidate is 569d3af3accc79f5dab7edb7f7f10b6504cebc5c, parent 87f0b5067c5d2fd50e8346ae33754f692fdf8cb9. Candidate actual ELF SHA-256 a4a3a7f64ad0ccfe90a5fcb8f06270aca757892f59593ae6fd7fbfbdf6c2b05e. Release Rust 1.100.0, Edition 2024 and original Cargo.lock. The sample scope is the bounded MGET service command. MSET and multi-key DEL are reference controls and unsupported-command checks for the candidate.

## Pinned official reference behavior

The Stage 83 source builds are Redis 8.12.0 at 215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2 and Valkey 9.2.1 at d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef. Actual official servers and CLIs are below the pinned Stage 83 reference directories. Each ran its matching official CLI and redis-py 6.4.0. The wheel matches the SHA from the official PyPI version record. The common CLI JSON control forces RESP2 with --json -2 because --json alone may attempt HELLO 3. A setup attempt against the candidate returned the correct JSON after a HELLO 3 warning. The final RESP2 control checks absence of a client warning. The earlier official default-JSON observations remain in upstream-default-json.json.

| Reference operation | Redis and Valkey results measured |
|---|---|
| MGET | Preserves argument order and repeats. Missing, expired and non-string keys produce nil. Empty bytes remain distinct from nil. Reading does not reset or clear TTL. Binary keys and values round-trip. Zero keys returns arity error. |
| MSET | Accepts pairs and duplicate keys. The last occurrence supplies the final value. Replacing a key clears its TTL. A malformed odd argument count fails before editing the already existing value or inserting the dangling key. |
| DEL key ... | Returns the number of actual deletions. Duplicate keys count once. Expired and absent keys add nothing. Zero keys returns arity error. |

Source inspection matches the observations. Redis t_string.c mgetCommand starts at line 718 and msetGenericCommand at 757; db.c delGenericCommand starts at 1468. Valkey t_string.c equivalents start at 570 and 588; db.c deletion starts at 912. MGET loops over argv order and appends one reply slot per requested key. MSET validates arity before storing each pair in command order with no TTL-preserving flag. DEL iterates keys, expires if necessary and increments only for a successful deletion. These controls do not cover cluster, replication, physical power failure or atomicity between independent pipelined commands.

The official single-command CLIs used here printed a protocol ERR but exited zero for tested arity failures. redis-py raised ResponseError. The CLI pipeline acceptance requires actual errors 0, replies 2, exit 0 and checks the binary state through a second client.

## Candidate results

| Control | Memory | Sync |
|---|---|---|
| Both official CLIs and redis-py RESP2 | Pass | Pass |
| One / 63 keys, duplicate, missing, empty, binary values; zero / 64 rejected | Pass | Pass |
| Exactly 1,052,672 response bytes | Complete exact payload | Complete exact payload |
| 1,052,673 response bytes | One ERR, next MGET/PING intact | One ERR, next MGET/PING intact |
| Eight TCP split boundaries and half-close after complete input | Pass | Pass |
| Same absolute TTL on two keys, repeated positions, missing slot | Four rounds observed live and expired, zero mixed replies | Four rounds observed live and expired, zero mixed replies |
| Slow reader, eight maximal replies and one later SET | Independent peer progressed. Later SET deferred until output drained | Independent peer progressed. Later SET deferred until output drained |
| Acknowledged state after process SIGKILL and reopen | — | Full values, remaining TTL and identical read-only WAL verified |
| Native 524,289-byte value | Fixture is durable-only | One ERR, next Pipeline replies intact, original WAL unchanged |
| Actual fdatasync then reported EIO | — | One original frame recovered. MGET and write suffix absent |

For the reply cap, the fixture requests two 524,288-byte slots and a 4,061-byte slot. The sum includes the three-element array header, each bulk header and each terminator. Replacing the 4,061-byte slot with 4,062 bytes yields one whole-response error before emitting an array prefix. The next replies remain byte-aligned. The per-bulk fixture inserts 524,289 bytes through the native library only. The service can open its original WAL and return one bounded error without mutating that value.

The slow reader uses a small TCP receive buffer, waits for the service socket to show 1,587,200 queued payload bytes, and verifies another connection completes PING and MGET before the slow sender's suffix executes. It then drains and byte-checks all eight replies, after which the later SET reply and value are visible. This exercises backpressure, not a universal memory or service-capacity result.

The candidate sends all borrowed MGET values to the encoder within one call to Engine::read_many_dyn. Buffer length validation and emission occur within the same snapshot. Source tests force the service snapshot to cross a TTL boundary; the real TCP control observes both sides of a common absolute deadline while checking two keys, repeats and an explicit missing key. The TCP case alone does not prove concurrent embedded interleavings.

The Sync SIGKILL starts after the fixture observed successful writes. MGET reproduces exact values and live TTL after reopening the original directory, and successful reads leave the WAL byte-identical. A separate inherited real-sync-then-EIO control sends write, empty line, MGET, write suffix and ECHO in one input. It obtains MISCONF followed by EOF, with one WAL frame and one sync. After SIGKILL/reopen the first uncertain write is present and the write suffix is absent. Process crash evidence does not establish physical power-loss behavior.

Both official CLIs and redis-py observe explicit errors for the unimplemented candidate MSET and multi-key DEL, and the fixture verifies no key was altered. These two candidate commands are unavailable. The official behavior table alone cannot qualify their implementation.

## Reproduce

Use cnb-igu with /workspace/nazo-stage83-sync, /workspace/nazo-cli-pipe-20801/official-pipe.py and /workspace/nazo-next-sync/barrier.so from the earlier fixed studies. All processes are owned loopback instances. Controllers use the existing shared timing lock. CPUs 253 and 254 identify the server and controller on this guest. Use a fresh work directory on reproduction.

~~~sh
# From a checkout containing the fixed candidate:
git archive --format=tar --output=source.tar 569d3af3accc79f5dab7edb7f7f10b6504cebc5c \
    Cargo.toml Cargo.lock rust-toolchain.toml README.md src crates
# On the guest in /workspace/nazo-multi-kv-20901:
mkdir -p source out fixture-source/examples
git get-tar-commit-id < source.tar
tar -xf source.tar -C source
(cd source && cargo +1.100.0 build --release --locked --offline -p nazo-state-server)
python3 -m pip install --no-deps --prefer-binary --require-hashes --target python -r requirements.txt
export PYTHONPATH="$PWD/python"
python3 upstream.py
tar -xf source.tar -C fixture-source
cp native-fixture.rs fixture-source/examples/native-fixture.rs
(cd fixture-source && cargo +1.100.0 build --release --locked --offline -p nazo-state --features persistence --example native-fixture)
cp fixture-source/target/release/examples/native-fixture native-fixture
python3 candidate.py
(cd source && cargo +1.100.0 test --release --locked --offline -p nazo-state-server)
~~~

The original guest expanded the verified wheel into the isolated python directory. No wheel, executable, source archive, fixture WAL, or complete build log is included. environment.txt records exact dependency, source and ELF identities. The compact JSON observations contain wire sizes, digests, decoded responses and recovery state.

