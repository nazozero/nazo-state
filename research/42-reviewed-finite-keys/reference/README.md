# Official tx2 reference observation

One untimed throughput pass (2 seconds) and one fully timed latency pass (5 seconds) for each of four engines share one exact, release-built driver. The 0.25-second warmup and complete final-state scan run outside the measured phase. Each process uses four callers, 65,536 prefilled integer counters, 256 shards where configurable, CPU mask 0–3, and seed 42. Durability is disabled. Each successful operation selects a pair of neighboring keys, increments the first and decrements the second.

Nazo-State uses public `Store::transaction`. Kevy Embedded 7.0.0 uses its public `atomic_all_shards` form for a multi-shard store. Redis and Valkey execute an atomic cached Lua script over loopback TCP, with pipeline depth one. Server-side shard counts are intrinsic to the implementation. Each process validates the exact final delta for every counter, including warmup. This shared workload covers successful, prevalidated operations; broader transaction APIs, rollback and durable recovery have separate evidence.

The RSS and PSS columns contain sampled process peaks in KiB. For a server-backed workload the combined peak uses contemporaneous client and server samples. Process CPU uses the high-resolution client process clock and the server's /proc CPU ticks. The total CPU/op charges both. Each latency pass times every complete adapter invocation. Its P95/P99/P99.9 are independently reconstructed from the merged HDR histogram with more than 100,000 observations. One run per engine/pass describes this host; it does not estimate run-to-run variation. The order of engines is reversed between passes.

For a reproduction, build the reviewed candidate's `acceptance-closed` executable per the parent build receipt, obtain the Redis server from its pinned clean source checkout, and provide the pinned Valkey release archive and Kevy crate as identified in `acceptance/versions.json`. Run the following command from this directory with paths appropriate for the host. The script takes the same exclusive measurement lock used by the primary panel. It checks the driver, Redis revision, Valkey archive and Kevy crate, writes eight full JSON receipts under a fresh raw directory, and exports the compact CSV and metadata. The recorded run explicitly verified the closed ELF digest. On an independent rebuild the script records its new digest; optionally use `--expected-closed-sha` to pin a particular executable. Use an allowed four-CPU mask for a different host.

```bash
python3 reference.py --closed "$CLOSED" --redis "$REDIS" --valkey "$VALKEY" \
  --versions "$REPO/acceptance/versions.json" --redis-source "$REDIS_SOURCE" \
  --valkey-tar "$VALKEY_ARCHIVE" --kevy-crate "$KEVY_CRATE" \
  --cpus 0,1,2,3 --raw "$NEW_RAW_DIRECTORY" --out "$OUTPUT"
```

The measured B executable was built locally from the reviewed source, using the pinned Rust acceptance manifest and the official Kevy crate. Its release text section matched the independently built plain f65cb176 executable byte for byte. The full ELF digests differ, and neither binary is distributed here. The Redis binary reported the expected version and tracked Git commit from a clean source checkout. The Valkey binary reported the expected version. Its tarball hash and five relevant build-tree files match the pinned release. These source checks and the recorded server ELF hashes identify the artifacts examined; this review did not perform reproducible clean builds or verify signatures for those two existing server binaries.
