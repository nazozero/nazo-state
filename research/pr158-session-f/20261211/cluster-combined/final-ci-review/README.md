# Session F: independent Cluster CI and normal TCP evidence audit

This is an offline audit of retained evidence. It did not rerun compilers,
database services, old-source failure controls, or performance workloads.
The script checks immutable Git objects, five complete job logs, three job API
snapshots, and the original normal-TCP artifact ZIP. Its output is `report.json`.

## Result

`verify.py` completed **367 evidence checks with zero errors**. These are
integrity, source identity, actual-execution and protocol-observation checks;
367 is not a database test count.

| Object | Exact source | Actual observed result |
| --- | --- | --- |
| Transition Engine run 48790971111 | `2817b710f6e3268f89d85f3bffcc59078226a451` | correctness 150003828994 and release-correctness 150003828456 success; optimized-correctness and native-service skipped |
| Combined Engine run 48793409926 | `cb6109a5ee68834ab87754a2102de13acf1c9089` | correctness 150012141224 and release-correctness 150012141988 success; optimized-correctness and native-service skipped |
| Combined normal TCP run 48793409973 | same combined source, tree `82f7ec764a984be0267c568877f9c9ee82c41fcf` | local-native-sync-topology 150012141516 success |

The transition log contains all **11 named demotion tests actually `ok`**.
The combined log contains **22/22 named tests actually `ok`**, matching all
11 demotion and 11 UPDATE test functions from the exact source. The complete
service library summaries are respectively **175 passed / 1 ignored** and
**186 passed / 1 ignored**. The ignore explicitly requires an io_uring-enabled
kernel. Nested child-test summaries are not mistaken for the complete library
summary. Both are unoptimized test builds with debuginfo, not the skipped
optimized test job.

Both Engine logs bind the correct checkout and successful source-manifest
check. The combined manifests report 2,496 files. Full-workspace/all-targets/
all-features Clippy retains `-D warnings`. The default release command exits
zero and the source sets ThinLTO; its recorded service codegen-unit override
is 128. The supplied release logs establish the build and execution commands,
not a new independent verbose-rustc/ELF profile audit.

Both release logs retain 27 Linux admission controls, 21 named native Write
fault cases, 12 bounded-batch fault cases, five service-contract results and a
successful directory-sync result. Native `write_contract`, `owned_many_durable`
and directory helper tests are debug builds even though their job is named
release-correctness. The actual release server is separately invoked by the
service controls. None of this turns the 22 new Cluster tests into ThinLTO
test executions.

## Actual TCP build and retained observations

Original artifact: `pr158-f-cluster-network-48793409973-1.zip`, **307,805 bytes**,
SHA256 `792c5a7ef437a8f32820656e89a4e6952c861b6d67e501581c47d4573cce00f7`.
All **36 members** pass ZIP CRC. All present runner-inventory members match
their exact size and SHA256. The nine recorded source/input hashes match Git
objects at the combined commit; the archive's Cargo JSON stream matches its
recorded hash and exact executable artifact.

The real TCP executable uses default service features:
`default, probabilistic, sentinel, timeseries, vector`. Cargo reports O0,
debuginfo 2, debug assertions and overflow checks enabled, `test=false`.
The server executable itself is not in this artifact. The runner recorded
800,998,184 bytes and SHA256
`31ef2a36c60dd95cb563e909bd7d29ea711261bb5416fe3968a3f93d08bd357c`;
this audit does not claim to have independently rehashed absent ELF bytes.

The archive includes **74 routing/restart** and **101 failover/rejoin** custom
request/reply records. The total of 175 includes repeated readiness and ROLE
polling, so it is not 175 independent test cases or 175 unique assertions.

The offline checks bind selected raw replies to the driver's normal contracts:

- Three local Nazo primaries cover 16,384 slots. RESP2/3 return one local SET
  success and the correct MOVED target from the other nodes. GET, CROSSSLOT,
  SELECT/SWAPDB restrictions, ASK imports and RESTORE-ASKING's command-local
  permission are checked. The original owner returns the same node ID and
  stored value after its process is killed and restarted.
- A fourth Nazo node is configured as a replica. The original primary's SET
  receives OK, same-port WAIT returns one, and READONLY GET on the replica
  observes `committed`. After the driver's primary process kill, the replica
  reports master and retains the value. The old primary restarts as a replica
  of the promoted node, first transiently reads its old `committed` value and
  then reaches `promoted`. That transient observation remains in the raw data.
- Public CLUSTER FAILOVER is accepted on the rejoined node. Subsequent ROLE
  replies show it as master and the previous promoted node as its replica,
  with the corresponding upstream ports. The final recorded GET retains
  `promoted` after this manual transition.
- All seven node data directories use native Sync, and all seven WAL files
  are retained. No Redis server participates. Redis CLI 8.12.0 and redis-py
  8.2.0 are clients; the source asserts CLI create/check and redis-py RESP2/3
  routing, pipelines, failover reads and subsequent `manual` writes/reads.

The recording wrapper covers custom `Connection.request` calls. Redis-py
requests, raw asynchronous pubsub reads, CLI output and replication/bus
traffic are not captured as wire rows. Their source assertions plus the
successful exact-source worker are separate evidence; this audit does not
invent missing raw observations. The reported single promotion interval of
1.812 seconds is one functional observation, not a latency distribution.

Seven zero-byte hidden database `.lock` entries appear in the runner's hash
inventory but were omitted by artifact upload. Each missing entry has the
empty-file digest. This omission is explicitly retained; no missing file was
reconstructed or represented as present.

## Boundaries

This evidence supports the scoped admission/UPDATE controls and the selected
real loopback startup, routing, process restart, election/rejoin and manual
failover contracts. It does not establish captured PSYNC or FULLRESYNC traffic,
the exact resynchronization mode, or actual UPDATE packet incidence in the TCP
scenario. The new UPDATE code is exercised by the separately named unit tests.
It does not prove physical power-loss behavior, every intermediate config-save
interruption, cross-machine behavior, or throughput/P99/CPU/memory improvement.

A's newer feature-graph integration still needs its own checks. The earlier
source review's automatic-promotion admission scope and predictor-copy cost
remain separate work; successful normal failover does not establish every
concurrent promotion schedule or a performance benefit.

## Reproduce without rerunning workloads

Supply the five `.log` files and three `jobs_<run>.json` files named in
`verify.py`, the original ZIP, and a Git repository containing both immutable
source commits:

```bash
python3 verify.py \
  --logs /path/to/ci-logs \
  --zip /path/to/pr158-f-cluster-network-48793409973-1.zip \
  --repo /path/to/nazo-state \
  --output report.json
```

The output records the hashes of every supplied log/API/ZIP input, all actual
test names, job identities and conclusions, protocol checkpoints, known
missing artifact members and every check result. Only Git reads and local
file parsing occur.
