# Candidate result for 21002

The measured source is 726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63, with F core parent c0e4b1f21f1eb214c9b0a956e886fdca0f468d61. The actual Linux release ELF SHA-256 is 9a756919d6d49221f8850dc9a1e15c121c57bdc58dbd2184229a0ef30976d686. Rust 1.100.0, Edition 2024 and the frozen Cargo.lock. The production-source and tested-output digests are retained in candidate-environment.txt.

Freeze commit 556fae46c7b09687ffa3b601453de0dc793d1991 changes only docs/convergence/source-manifest.json. The four service and test blobs are identical to 726dd6b3. The original archived source check failed on exactly those stale entries, retained in original-manifest-check.json. Replacing only the manifest in a separate copy of the tested archive checked all 137 files successfully. See final-manifest-check.json and identical-blobs.txt.

## Service and client controls

| Control | Memory | Sync | Official standalones |
|---|---|---|---|
| Redis CLI, Valkey CLI, redis-py 6.4.0 | Pass | Pass | Pass |
| MSET 31 pairs | Accepted | Accepted | Accepted |
| MSET 32 pairs | Protocol ERR and EOF, no write | Protocol ERR and EOF, no write | Accepted |
| DEL 63 keys | Accepted | Accepted | Accepted |
| DEL 64 keys | Protocol ERR and EOF, no deletion | Protocol ERR and EOF, no deletion | Accepted |
| MSET 1,052,672-byte input | Exact writes and following PING | Exact writes and following PING | Accepted |
| MSET 1,052,673-byte declaration | Protocol ERR and EOF, no pair written | Protocol ERR and EOF, no pair written | Complete frame accepted |
| Fragmentation, Pipeline, binary values and empty values | Pass | Pass | Pass |
| ACK-confirmed MSET and DEL, SIGKILL and original directory reopen | — | Exact retained values and deletes | AOF always passes the reference ACK control |

The server writes were equality-checked, including repeated last-wins pairs, binary keys, TTL removal on replacement, and odd-argument refusal without a mutated prefix. DEL counts each live key once despite duplicates and ignores missing and expired keys in its return count. The valid at-cap request includes all wire encoding. For the rejected candidate case, only the prefix through the final bulk length was sent. The bad declaration itself crosses the frame cap and closes the socket with no unread payload obscuring the error. Official acceptance at these particular counts and sizes does not establish their maximum limits.

Actual CLI pipeline outputs give three replies, zero errors and exit 0. Each mode also uses redis-py for exact binary state oracles. The picked Sync successful MSET and DEL each append one complete CRC-checked original WAL record before their ACK has been observed. After SIGKILL, reopening the same directory retains both selected inserted values and both deletions, and does not alter that WAL. The earlier 5dbc22cd reference deliberately remains an unsupported-command contrast.

## Failure outcomes

Each condition was run for both MSET and multi-key DEL, with a pending MGET, write and ECHO on the same connection.

| Injection or signal | First command and wire outcome | Recovery |
|---|---|---|
| Real fdatasync succeeds, then EIO reported | MISCONF and EOF with one complete first frame | Both changes recover; later writes absent |
| Real 20-byte WAL header write, then /dev/full returns ENOSPC on payload | MISCONF and EOF, no second frame | Partial header removed; original useful WAL digest and both original values restored |
| SIGKILL at recorded fdatasync entry, before actual syscall | No ACK before kill | Observed whole first frame for each operation; no single-side recovery or later write |

The ENOSPC injection is an actual kernel error from /dev/full on the intercepted payload. No real storage device was filled. These outcomes are about a process crash and the corresponding durable/store contracts. They do not certify physical power-loss behavior.

## Expiry, physical deletion and tombstones

The wire fixture shows legacy single-key DEL still produces one tombstone each for an expired key and a never-existing key, both replying 0. Candidate multi-key DEL on expired, missing, expired replies 0 and writes a single frame with two distinct Delete records. All remain absent on reopen.

The native fixture establishes physical residency without a maintenance race. It installs one live resident and one soon-expiring resident, waits until the latter reads as absent without sweeping, then measures resident counts 2→1→0 in Memory and Sync. The first multi-DEL removes the expired resident but returns 0. The second removes the live resident and returns 1. Sync decodes exactly two newly synced frames with the expected tombstones and reopens with zero residents. This result is separate from the Redis/Valkey observable deletion count and from the companion concurrency tests.

## Local CI and reproduction

The local workflow equivalents in run-ci.sh executed in the 726dd6b3 archive and a separate target directory. The original source-manifest check returned 1 for metadata, then the isolated 556fae46 metadata recheck passed. The other 14 gates returned 0, including Rust formatting and strict Clippy, no-default and persistence tests, workspace debug and release, Linux admission injection, directory synchronization, bounded write faults, and the acceptance tool packages. ci-summary.tsv and ci-test-counts.txt retain the compact transcript. CI target binaries are separate from the one served in this experiment.

The reference and fault commands are in README.md. For the measured source use D:/self/c210-atomic-service-src.tar or an equivalent complete Git archive of 726dd6b3. Copy the fixture files into a new guest output directory if rerunning.

~~~sh
A=/workspace/nazo-atomic-wire-21002
cd "$A"
git get-tar-commit-id < candidate.tar
mkdir -p candidate-source native-source
tar -xf candidate.tar -C candidate-source
(cd candidate-source && cargo +1.100.0 build --release --locked --offline -p nazo-state-server)
export PYTHONPATH=/workspace/nazo-multi-kv-20901/python
bin="$A/candidate-source/target/release/nazo-state-server"
python3 atomic-check.py candidate --candidate "$bin" --output candidate.json
python3 ttl-tombstone.py --candidate "$bin" --output ttl-candidate.json
tar -xf candidate.tar -C native-source
cp native-expiry.rs native-source/examples/native-expiry.rs
(cd native-source && cargo +1.100.0 build --release --locked --offline -p nazo-state --features persistence --example native-expiry)
fixture="$A/native-source/target/release/examples/native-expiry"
"$fixture" "$A/out/native-expiry" > native-expiry-stdout.json
python3 verify-native-expiry.py native-expiry-stdout.json out/native-expiry/state.wal "$fixture" native-expiry.json
bash run-ci.sh
~~~

The CI script exits nonzero on the historical source-manifest difference when run on 726dd6b3. Validate the corrected 556fae46 source manifest separately on the actual tested archive with only its metadata replaced, or use a complete Git checkout of 556fae46. Candidate status, immutable source identity and every individual result are recorded alongside the scripts. No binaries, test WALs or complete build logs are attached.

