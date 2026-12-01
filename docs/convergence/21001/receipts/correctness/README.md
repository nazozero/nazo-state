# Independent owned-batch validation

The memory suite checks each width 0–64 and rejects 65 duplicate positions before publication. Its deterministic custom hasher routes four distinct keys either to one shard (0,4,8,12) or four shards (0,1,2,3). Readers take repeated reverse-order snapshots while the writer alternates a full replacement with deletion. Separate keys with identical 64-bit hashes stress lookup, growth, overwrite, deletion and movement of native heap ownership. A blocked destructor permits an independent reader on all participating shards before it resumes.

The persistence tests inspect the existing Postcard operation list in each NZSTATE1 frame, including CRC and length/complement checks. They exercise TTL removal, last-value wins, live/expired/repeated/absent deletion and the specified tombstones for missing keys. Deliberate value or key serialization errors and unwinds preserve state and WAL, permit further writes and reopen. A second thread can acquire the affected lock while rejected owned arguments are inside Drop, for both error and unwind.

The Linux probe operates only on an owned child's test WAL inode and becomes active after the initial three-key batch. On the ext4 guest volume it intercepts actual write/fdatasync calls. Partial payloads are written to the file; the ENOSPC/EIO statuses are injected. For post-sync EIO the real fdatasync has returned success. An external parent sends SIGKILL at a partial payload, after successful sync before return, and after a complete ACK. Each boundary is tested with one replacement and one removal. The independent verifier parses CRC-checked frames before and after reopen. The Rust reader also checks the values of all four keys and the operation count per recovered frame. These cases establish the named software and process-kill outcomes on this filesystem. Physical device power-loss behavior is outside the observation.

## Reproduce from the fixed candidate

Choose a new writable ext4 directory for state and an output folder for receipts. Run with Rust 1.100.0, a Linux C compiler, Python 3 and findmnt.

```sh
export NAZO_TEST_DIRECTORY=/path/on/ext4
cargo +1.100.0 test --locked --features persistence --test owned_many --test owned_many_durable -- --test-threads=1
cargo +1.100.0 test --locked --features persistence --test owned_many_durable --no-run --message-format=json > /tmp/owned-many-build.jsonl
test_bin=$(python3 -c 'import json,sys; print(next(m["executable"] for m in map(json.loads, open(sys.argv[1])) if m.get("executable") and m["target"]["name"] == "owned_many_durable"))' /tmp/owned-many-build.jsonl)
python3 tools/acceptance/check_owned_many_faults.py --test-binary "$test_bin" --data-root "$NAZO_TEST_DIRECTORY" --output /fresh/evidence/faults.json
```

Every failed or uncertain operation is checked before any other write: error arms attempt a read with a fail-on-admission callback, a new replacement and a removal, all of which must be rejected. On reopen an incomplete trailing frame is truncated to the exact byte offset of the old frame. The fully synced but negatively acknowledged frame is recovered in the EIO-after-sync case.
