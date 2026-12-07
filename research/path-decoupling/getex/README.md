# Persistent GETEX with a borrowed after-image

**Decision: archive the candidate.** `candidate.patch` uses the resident bytes when a GETEX operation must append a complete after-image to the WAL. Eliminating one payload-sized allocation was reproducible. The end-to-end throughput, CPU and tail results did not establish a repeatable overall improvement. The production paths remain those of `8e06832df9726a91994de3fa9e9b784b83a5aa2e` for this experiment.

## Mechanism and contracts

On the baseline, GETEX with a new expiration or removal of an existing expiration first builds the bulk reply, copies the complete live value to a new `Vec`, and returns `Change::Put`. The candidate lets the predicate used by `PersistentStore::set_expiration_if` inspect the already borrowed `EntryRef`. The adapter appends a bulk reply into the connection buffer, then the existing expiration method serializes the borrowed value into the same WAL format, waits for the selected commit policy, and edits only the resident deadline under the same shard guard. A past deadline returns the predecessor and removes the key. An oversized return, a missing key, and PERSIST on an already permanent value write no frame. The pure read form of GETEX keeps its original read path. Memory mode remains a control outside this runtime edit.

The Linux/glibc allocation diagnostic intercepted `malloc` and `realloc` requests exactly equal to the tested value length inside the real server. After four warm-up commands the 16 alternating deadline updates took 16 matching allocations on baseline and zero on candidate in each of Write/Sync and 32 B/256 KiB. Ordinary GET and permanent GETEX PERSIST recorded zero in both builds. These counts exclude other allocation sizes, other glibc entry points and the kernel. WAL serialization and response buffering still copy bytes.

## Paired measurements

AMD EPYC 9V74 x86-64, Linux 6.18.64, Rust 1.100.0. The server ran on CPU 0, the validating client on CPU 1, using a single established loopback connection. Every run used its own empty directory on ext4 `/dev/vdb`. Pipeline depth was 8 for Write and 2 for Sync. GETEX alternated `PXAT` and `PERSIST` on one live binary key. The client compared each complete reply to the expected bytes. Timing includes that verification. Process CPU sums kernel scheduler runtime across service threads. PSS is the ending `/proc` sample while the key and connection are still live. WAL bytes are the physical files' aggregate logical-size growth during timed windows. The exact absolute timestamp chosen per process may vary its varint length. The service checks the same future expiration after reopening within 2 ms of the client time bracket.

Each row below is the median of six paired candidate/baseline ratios. Higher throughput and lower CPU/P99 are better. P99 measures an entire pipeline batch. A split window uses eight back-to-back timing windows with an explicit checkpoint between windows outside timing. The long window is continuous, has no intervening checkpoint, and used three arms covering all six orderings including a second execution of the identical baseline ELF.

| Case | Short throughput / CPU / P99 | Split throughput / CPU / P99 | Long throughput / CPU / P99 | Identical baseline repeat, long |
|---|---|---|---|---|
| Write GETEX 32 B | 1.010 / .891 / 1.182 | 1.134 / .908 / .911 | 1.147 / .834 / 1.027 | 1.194 / .825 / 1.070 |
| Write GETEX 256 KiB | 1.445 / .680 / .746 | .943 / 1.076 / .861 | .987 / .943 / 1.564 | .994 / 1.033 / .922 |
| Sync GETEX 32 B | .969 / 1.032 / .986 | 1.040 / .970 / 1.005 | 1.161 / .770 / .691 | 1.097 / .873 / .685 |
| Sync GETEX 256 KiB | 1.018 / .918 / 1.335 | .880 / 1.411 / 1.680 | 1.268 / .638 / .694 | 1.299 / .599 / .628 |
| Write GET 256 KiB | 1.054 / .974 / .591 | 1.021 / .984 / 1.020 | .950 / 1.068 / 1.826 | 1.011 / 1.012 / 1.145 |
| Sync GET 256 KiB | 1.141 / .864 / .838 | .893 / 1.161 / 1.009 | 1.023 / 1.093 / .796 | 1.067 / 1.014 / .847 |

In the split large-value windows ending PSS fell 9–10% in all six pairs in both modes. In the continuous large-value windows it rose in all six pairs for both modes (median ratios 1.050 Write and 1.063 Sync). In short large-value runs P99 is the maximum of only 12 Write or 48 Sync batches. The long large-value runs give 64 Write and 256 Sync batches each. Keep tail estimates tied to these sample counts. Raw panels contain 72, 72 and 108 processes with timed measurements, respectively. Every measured process was killed after acknowledged changes, then restarted and queried to verify permanent, future and past-deadline outcomes. These process failures do not exercise power loss.

## Reproduction

Build `nazo-state-server` at the pinned baseline and a detached checkout with `candidate.patch` applied, with `cargo build --release --locked -p nazo-state-server` in separate build directories. All files below are relative to this directory, B/C are the two executable paths, and DISK is a writable ext4 directory with at least 160 MiB free. CPU arguments and round counts can be supplied to the drivers. The raw rows include SHA-256 identities of the measured executables.

```sh
python bench.py "$B" "$C" "$DISK" pairs.csv
python bench.py "$B" "$C" "$DISK" extended.csv --windows 8
python control.py "$B" "$C" "$DISK" control.csv
python summarize.py >summary.csv
cc -Wall -Wextra -Werror -shared -fPIC -O2 count_alloc.c -o /tmp/getex-count.so
python alloc_probe.py "$B" "$C" "$DISK" /tmp/getex-count.so >alloc.csv
python wal_failure.py "$B" "$C" "$DISK" >wal-failure.csv
```

The fault probe starts a real server, acknowledges an expiring value, then imposes a per-process file-size limit so GETEX PERSIST's WAL append can write 0 or 7 bytes. In all eight baseline/candidate × Write/Sync × limit cases a queued PING returned PONG, the failing command returned only MISCONF, and a fresh process after SIGKILL recovered the original bytes and expiration. The candidate passed `cargo test --release --locked -p nazo-state-server --test tcp rejected_oversized_return_preserves_native_bytes_and_expiration` and `cargo test --release --locked --all-features --test ttl_durable` (8 passed, 1 subprocess entry point ignored), including predicate rejection across expiry and failed-journal behavior.
