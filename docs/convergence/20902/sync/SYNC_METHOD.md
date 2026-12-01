# Healthy single-flight Sync SET on the combined candidate

Baseline `ce9613752e4dcde5eaca050302e612e53300a7e2`, candidate
`89df60b57653f0ac139e5770e752e524cf85a49d`. This cell measures the
combined ordinary command path with a durable write callback and replacement
of an existing value. Both builds use the release service and inline writer.
The loopback client sends standard RESP2 multibulk requests with an identical
binary key and a different binary 64-byte value on every write. It permits
one outstanding command and checks each complete +OK before sending the next.
As a result the normal append path synchronizes each changing write before
acknowledgment. Sync operation counts follow the source and fixed workload;
neither system-call instrumentation nor physical power-loss testing was used.

Each arm starts a fresh server, a fresh Python client process, and an empty
directory on the qualified local ext4 mount. Seed SET 0 and GET 0 are before
timing. The client prebuilds requests, enables TCP_NODELAY, and records each
write's send-to-full-reply duration in monotonic nanoseconds. It includes the
request/reply checks and clocks in total wall and process CPU. After the timed
loop the driver reads the server and client smaps_rollup RSS/PSS, checks the
complete final live value, terminates the owned, quiescent server with
SIGTERM, and verifies all seed+N WAL frames in order (magic, length,
complement, CRC32 and exact key, value and absent expiry). Another fresh server
of the same version opens the directory and returns the exact final value.
The driver hashes the WAL both before and after reopening, then removes its
own temporary directory. The file is not compacted or truncated during the
cell.

There are six independent adjacent pairs, AB, BA, AB, BA, AB, BA, under the
shared repository timing lock. The server is bound to guest CPU 7 and the
client to CPU 8. The `plan` file identifies source and both release executable
hashes, kernel, filesystem, placement, schedule and workload before sampling.
Physical host exclusivity and upstream host/storage caches are unknown.
The server CPU reading is the Linux per-process CPU clock; /proc/PID/schedstat
is additionally retained for the service's main task. Client CPU uses the
Python process CPU clock. The numerator of every ratio is the candidate.
End-of-loop memory is a point sample, and client memory includes the Python
driver and preallocated command/sample arrays. Use the non-aggregated raw
ledger to calculate empirical nearest-rank percentiles at nanosecond
resolution. P99.9 requires 100,000 samples in each arm/role.

## Reproduction

Build the release server separately at each exact source SHA with its checked-in
Cargo.lock and `cargo +1.100.0 build --release --locked -p nazo-state-server`.
Select a fresh evidence output directory and a writable ext4 data root.
Run the included driver with the baseline and candidate executable paths:

```sh
python3 sync209.py smoke --baseline /path/to/base-server --candidate /path/to/combined-server \
  --data-root /path/on/ext4 --out /fresh/evidence --operations 256 --server-cpu 7 --client-cpu 8
```

The `formal-plan.json` argv records the final, independently run six-pair command.
Change guest CPU ids only to adapt this placement to another host. A JSON
receipt and an ordered raw nanosecond ledger are retained per arm. The
summary contains each paired ratio, all six medians' inputs and their range.
Smoke rows are excluded from formal results.

The successful 256-write placement/storage smoke took 0.133 s on the baseline
and 0.185 s on the candidate. From these durations, the six-pair short check
was fixed to 8,192 measured SETs per arm, 98,304 timed writes in total,
before formal recording. Each arm has 8,193 WAL frames including the seed.
Each formal row carries P95 and P99; P99.9 is null and the twelve samples
are kept separate. The filesystem had about 97 MiB free at formal planning
(see exact free byte count); this is a local guest storage condition.
The setup-only first attempt rejected the server's normal startup address
on stdout. The checker was corrected to require that exact address; the
successful smoke and all formal rows use the checked-in driver.
