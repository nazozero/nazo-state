# U → F native regression reproductions

Candidate ce9613752e4dcde5eaca050302e612e53300a7e2 against af3f425c13d345e168eddb91dec60ee53baee237. Each series follows repeat order 1 through 5. The reproducible command vectors and actual executable digests are in the indicated per-repeat raw archives. Use the single-arm reproduction command in README.md. Output directories and sample populations remain separate.

| Fixture | Observer and metric | Ratios, all five pairs | Paired median | First matched receipt IDs |
|---|---|---|---:|---|
| get-large | throughput ops_s | 0.852 / 0.842 / 0.952 / 0.813 / 0.426 | 0.842 | raw/0-get-large-throughput-{candidate,af3}.receipt.json |
| get-large | throughput cpu_ns_op | 1.216 / 1.316 / 1.023 / 1.213 / 1.514 | 1.216 | raw/0-get-large-throughput-{candidate,af3}.receipt.json |
| get-large | latency aggregate_p999_ns | 1.135 / 1.406 / 0.352 / 0.272 / 1.411 | 1.135 | raw/0-get-large-latency-{candidate,af3}.receipt.json |
| tx2 | latency aggregate_p999_ns | 11.283 / 7.342 / 1.053 / 3.978 / 0.998 | 3.978 | raw/0-tx2-latency-{candidate,af3}.receipt.json |
| 8dup | throughput cpu_ns_op | 1.707 / 1.340 / 1.347 / 1.788 / 1.490 | 1.490 | extra-raw/0-8dup-throughput-{candidate-dynamic,af3-static}.receipt.json |
| 8dup | latency aggregate_p999_ns | 1.714 / 1.233 / 1.292 / 1.095 / 2.507 | 1.292 | extra-raw/0-8dup-latency-{candidate-dynamic,af3-static}.receipt.json |
| 64 | latency aggregate_p999_ns | 0.976 / 1.785 / 1.128 / 1.595 / 0.697 | 1.128 | extra-raw/0-64-latency-{candidate-dynamic,af3-static}.receipt.json |

The public get-large fixture uses four pinned workers, 65,536 independent 16-byte keys, 64-byte values and 640,000 measured reads per process. The tx2 fixture performs one successful finite two-key update per operation on an 8,192-key set. For eight positions with two distinct keys the runtime reader must rediscover duplicate multiplicity. Its historical static comparator already has unique keys and weights available. Source-level causality for the public ordinary and transaction differences remains open. The original hardware allocation cannot establish cache, scheduling or code layout as the cause.

In the five fixed sparse-renewal fixtures the storage sweep saw a stale near deadline, inspected a median of 130,081 out of 131,072 resident keys and removed zero. The candidate median first-sweep wall was 1.514 ms, with five recorded independent events. Each case restored the exact final live state and rechecked the second sweep. All plans, receipt identities and adverse repeats remain available in this package.
