# 21002 atomic wire acceptance fixture

This directory fixes the official references, predecessor controls and the executable candidate gate. The predecessor and official panels have run. The current service candidate must be supplied by immutable source and actual ELF before the candidate gate is run.

## Observed reference contract

Redis 8.12.0 and Valkey 9.2.1 use the Stage 83 official source builds. Both matching official CLIs and redis-py 6.4.0 exercise the commands. The standalone result is in reference.json. RESP2 is forced in the CLI JSON array checks. Both tools' successful pipe reports include exit 0, errors 0 and 3 replies.

| Control | Redis and Valkey | Predecessor 5dbc22cd |
|---|---|---|
| MSET, 31 / 32 pairs | Both accepted | 31 reports unknown command. 32 rejects the RESP array and closes |
| DEL, 63 / 64 keys | Both accepted | 63 reports arity error. 64 rejects the RESP array and closes |
| Specific 1,052,672 / 1,052,673 byte MSET frames | Both accepted | MSET unavailable |
| Binary and empty values, duplicate keys | Exact values recovered. Last occurrence wins and overwritten TTL clears | MSET unavailable |
| Odd MSET arguments | Error before any attempted mutation. Following Pipeline replies remain aligned | MSET unavailable |
| DEL with repeats, missing and expired keys | Count includes each actual live deletion once | Multi-key DEL unavailable |
| AOF always after successful MSET and DEL replies, then SIGKILL | Selected inserted keys recovered, deleted keys absent | Unsupported multi-key commands are not used for an ACK claim |

The tested official boundary values show more permissive input than this particular Nazo service. They do not establish the official servers' absolute upper limits. The original source review is in #80's client receipts. The new references add targeted wire boundaries, fragmented binary commands and one AOF always positive SIGKILL control per server. No external EIO/ENOSPC equivalence is claimed.

Nazo's recompiled predecessor at 5dbc22cd578c70971c2499f60a16648e2ecfaa9a uses actual ELF e1bdfc42bcd3cbe904af65b8e4472b70b6508f861bef5328b95719be1ec9f736. Its unsupported errors preserve the existing values and the Sync WAL. Separately, the legacy single-key DEL fixture returns 0 for an expired key and for a key that never existed, but decodes one Postcard Delete operation in each new WAL frame. Both keys remain absent after reopen. Wire observations cannot distinguish an expired resident from a record already reclaimed by sweeping.

## Fault probe

The self-test in probe-selftest.json uses the predecessor's **single-key SET**, never a claim about candidate multi-key atomicity. Fault mode runs against a newly created owned service directory after two seed ACKs.

- **EIO after sync:** The probe performs the real WAL fdatasync, records success and reports EIO. The service returns MISCONF then EOF. The complete unacknowledged first change is recoverable; sent suffix commands do not execute.
- **ENOSPC on payload:** The probe allows the real 20-byte WAL header write, then directs the actual payload write to Linux /dev/full. The kernel returns ENOSPC. The test confirms one incomplete 20-byte tail in the real WAL and recovers the original useful WAL byte-for-byte. This is deterministic injected failure on the payload syscall, not a filled production filesystem. The guest refused unshare mounts; no shared volume was filled.
- **SIGKILL before sync:** The probe records entry into fdatasync but withholds the actual syscall. The controller requires silence before killing the service. Successful recovery may contain the entire candidate transaction or none of it. A single-side recovery and a suffix write are errors. The witness is a process crash, not physical power-loss certification.

Once a service candidate is built, atomic-check.py runs the full CLI/redis-py controls independently in Memory and Sync. It checks one WAL frame per successful MSET/DEL, exact ACK recovery and repeats all three fault modes on **both** multi-key operations. The legacy tombstone comparator records single- and multi-key expiry deletion frames separately. The native resident-expiry controls and other team's concurrent visibility experiments have separate scope.

## Offline rerun on the prepared guest

Use the cnb-igu fixed Stage 83 and #80 directories, the Python wheel already checked in #80, and fresh output paths. These commands require no network when those existing dependencies and Cargo caches are present. Python controls import #80's immutable source helper and Stage 83's AOF subprocess harness. The server affinity is CPU 253, controller 254. All owned service instances are loopback and use the timing lock.

~~~sh
A=/workspace/nazo-atomic-wire-21002
# Copy atomic-check.py, ttl-tombstone.py, fault.c here.
cd "$A"
mkdir -p out old
# Create old.tar with git archive from 5dbc22cd including Cargo.toml, Cargo.lock,
# rust-toolchain.toml, README.md, src and crates.
git get-tar-commit-id < old.tar
tar -xf old.tar -C old
(cd old && cargo +1.100.0 build --release --locked --offline -p nazo-state-server)
gcc -O2 -Wall -Wextra -Werror -shared -fPIC fault.c -o fault.so
export PYTHONPATH=/workspace/nazo-multi-kv-20901/python
python3 atomic-check.py reference --output reference.json
python3 atomic-check.py probe-selftest --output probe-selftest.json
python3 ttl-tombstone.py --output ttl-predecessor.json
# Once the immutable candidate has been built:
python3 atomic-check.py candidate --candidate "$CANDIDATE_ELF" --output candidate.json
python3 ttl-tombstone.py --candidate "$CANDIDATE_ELF" --output ttl-candidate.json
~~~

Only scripts and compact measured receipts are attached. The predecessor archive, build logs, native binary, official binaries, temporary WALs and shared interposer ELF remain on the guest. environment.txt binds the actual inputs.

