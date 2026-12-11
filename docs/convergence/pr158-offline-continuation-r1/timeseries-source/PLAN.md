# TimeSeries native peer / no-Lua diagnostic

This packet is **source only**. No build, test, server, perf, or benchmark was
executed while preparing it. Root will review and execute it. It changes no
product source, Cargo feature, public command, or endpoint.

## What the retained evidence actually covers

The original F run `48775007041`, source
`b266f875110e982443b9a03512973e52739253b2`, really ran the two-node Explicit
`TS.MGET` / `TS.MRANGE` probe. Its 14 recorded checks passed, and the original
wire requests and replies are retained here. The entire original job still
failed at its separate negative compiler-API gate. The archive SHA-256 is
`f078f1b6bdae55306eb1ad6a34cbf619228d6a4704294eca1027a6da30a631d8`.

The raw normal Cargo records for the `server-timeseries-only` cell also contain
`omnilua` with `coroutine,debug`. That F-only source had no service Lua feature
selector and had a mandatory Lua dependency. Thus the service feature array
`["timeseries"]` does **not** make this old run a no-Lua experiment. Its normal
build also reused a target populated by its test build; this packet does not
retroactively claim an isolated fresh normal closure or rehash an unavailable
old ELF. `historical-evidence-review.json` names the exact subset independently
read from the original ZIP, with individual hashes. It is not another review
of every F matrix cell.

The last F branch run found by the read-only GitHub query is `48786788278`,
source `101e99c5d4f9e0f5ebc99b81ce5915ac17d54dd5`. Its workflow selects only the
two-cell `matrix-api-negative.json` on push, and its Cargo manifest still has
mandatory Lua. The source and the finite branch-run query are retained. The
query is not an exhaustive search of every repository branch.

Current e08's ordinary Engine workflow runs a full service test suite without
Lua and checks its actual capability features. However its TimeSeries tests
exercise inventory, local compaction/MULTI, and Embedded operations. The source
contains no real two-node `TIMESERIES.CLUSTERSET` test there; the separate F
Python probe is not called by that job. The older D eager no-Lua harness likewise
selects ordinary Lua-capability/worker/diagnostic tests, not this remote probe.
No later actual no-Lua two-peer execution was found in the retained evidence.
The four-capability audit is explicitly source-only, not that missing execution.

## Fixed source and build contract

Both closures use the exact same product source:

* commit `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`;
* tree `882c9214b327023a414b7ddd898910a3977a2c79`.

`run.py` requires a clean checkout at that identity. It builds only the normal
`nazo-state-server` library and binary, with package selection and two separate,
initially empty target directories. No workspace build, libtest, example,
benchmark, or dev test is used to supply the executable. The builds are O0,
debug-info 0, debug assertions and overflow checks enabled, declared CGU256 and
LTO off; these are correctness artifacts, not performance artifacts. The raw
verbose Cargo commands/output, exact manifests, feature arrays, freshness,
normal/test profile identity, selected rlibs and executable file hashes are
retained. CGU/LTO declarations and the raw verbose compiler output remain
available; the Cargo JSON profile is not misdescribed as containing those two
fields.

| Configuration | Service features observed exactly | Native features observed exactly |
| --- | --- | --- |
| `full` | `cluster,default,json,lua,probabilistic,replication,search,sentinel,timeseries,vector` | `fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector` |
| `timeseries` | `timeseries` | `fixed-clock,key-watch,persistence,timeseries` |

The first configuration is the complete default product capability set, with
Cluster compiled but not enabled at runtime. The optional research-uring example
feature is not a product capability and is not enabled. The second requests
`--no-default-features --features timeseries`. All three product artifacts must
be fresh normal artifacts with exact source/manifest paths and exact feature
arrays. The TimeSeries-only compiler artifact stream must contain none of the
Lua runtime/library/parser/GC/VM/codegen targets. The full stream must contain
actual `omnilua` and `nazo_lua_libraries` artifacts. `cargo tree` alone is not
treated as the closure proof.

## Identical two-peer business contract

Each configuration starts two owned loopback services, each with connection
limit 32. Both use the same Explicit CRC16 topology, commands, local fixture,
passwords, and expected logical data. The original F key selection and ordinary
two-node sample setup are retained in substance; the inventory expectation now
distinguishes full compiled Cluster from the truly absent Cluster selector.
No runtime Cluster activation or Redis external peer is needed.

Before activating distribution, the fixture establishes actual local results
on each node. The expected distributed result is their complete keyed union;
only outer shard completion order is normalized. RESP2 tags, raw value strings,
labels and their order, sample order, and integer timestamp strings are retained
exactly. There is no float conversion of timestamp or value fields.

Seven queries execute through **both** coordinators in both configurations:

1. QUERYINDEX for the two ordinary samples.
2. MGET WITHLABELS for the same samples.
3. MRANGE WITHLABELS for the same samples.
4. MGET LATEST of a compaction destination.
5. MRANGE LATEST of that destination.
6. An exact range including `2^53-1`, `2^53+1`, and `2^53+5`.
7. Reverse range with COUNT 2 over those exact timestamps.

The local fixture separately asserts raw integer replies and commits three
compaction samples in one actual MULTI/EXEC. LATEST's source has a real live
deadline; the stored rows' binary DUMPs must remain identical after all reads.
The distributed EXEC context retains the existing explicit rejection; no
recursive fanout is moved into a transaction or script. This finite probe does
not claim to prove arbitrary concurrent compaction or remote ACL/data snapshot
linearizability. The existing remote `MULTI; ACL GETUSER; EVAL_RO; EXEC` source
boundary remains a requirement for any future implementation.

Both nodes require transport AUTH before the distributed phase. Actual fresh
connections demonstrate unauthenticated/wrong-password rejection and correct
password acceptance. A named viewer is installed on both nodes, allowed only
the first node's ordinary sample. Its MGET must reject the complete result when
the other peer's matched sample is denied, even though the transport credential
is the full-access default user. A missing Lua error is retained as failure of
that ACL contract, not counted as successful permission validation.

Every ordinary remote query is followed by PING on the same connection. Final
ordinary SET/GET and binary source-row checks run even after the expected
no-Lua errors. Whole-result errors are retained; a local-only partial success
is never accepted as a complete distributed result.

## SELECT is a separate characterization

The fixture also creates different values under the same logical keys in DB7,
captures both DB7 local baselines before topology activation, then actually
queries DB7 through each coordinator after activation. The current transport
source does not send SELECT. The result is therefore recorded against the full
DB7 union, with any failure preserved under `select-characterization`.

This does not silently select DB0 for the caller, change the expected DB7 data,
or count a failed namespace check as a pass. It is excluded only from the
specific DB0 Lua-dependency causal control. A future peer implementation must
resolve this namespace contract explicitly, not hide it inside the Lua fix.

## Outcome classification and execution ownership

Both configurations' complete raw records are retained before classification.
The full DB0 control must pass its actual fixture, query, ACL, context, and
state checks. A no-Lua counterexample is accepted only when all 14 remote query
observations have the specific existing Lua-dispatch failure: QUERYINDEX names
unknown `EVAL_RO`, and the other queries fail the remote MULTI command admission.
The named ACL query must reach the corresponding missing-command rejection;
all remaining no-Lua fixture/state/context/framing controls must pass.
Timeout, crash, malformed frame, arbitrary error, missing case, build failure,
or partial results cannot be substituted for that counterexample.

`counterexample-observed` exits **1**, with a completed diagnostic and failed
product contract explicitly separated. An unexpected result exits 2 and remains
available for review. If the Lua hypothesis is refuted, any independent SELECT
failure still makes the product contract false and exits 1. This kit is not a
functional pass or performance acceptance just because it completed.

The reused `owned.py` supervision is the already reviewed CI144 ownership
mechanism; only its descriptive strings change. Each Cargo/probe child has an
owned process group. After the leader is reaped, the supervisor only checks
absence and never signals an old numeric group. The probe's services inherit
its group and have their own direct-child handles; its normal cleanup signals
only those children while still unreaped, waits, and records exact exit status.
Each service startup is bounded at 15 seconds, each connection at 8 seconds,
each full probe at 240 seconds, and each Cargo build at 1800 seconds. A probe
service requiring KILL or exiting before controlled teardown invalidates that
probe. SIGTERM to Python enters its cleanup path. Unknown group cleanup stops
further stages and permits publishing only the execution receipt, not hashes or
copies of potentially live raw logs. No unrelated process or lock is touched.

The outer runner only copies raw evidence to `*-public` after every stage is
quiescent. The workflow uploads that public directory even when the functional
diagnostic exits nonzero. Target artifacts remain separate and are not included
in the raw evidence archive; their verified hashes and raw Cargo provenance
identify the actual run. This is finite functional diagnosis, not persistence,
arbitrary race, mixed Redis compatibility, or throughput/P99 acceptance.

## Execution by root

After review, run on an execution host with enough room for two fresh O0 targets:

```text
python3 -B run.py --repo /absolute/clean/e08-checkout \
  --output /absolute/new/ts-peer-evidence --target /absolute/new/ts-peer-target --execute
```

The included workflow separately checks out the pinned e08 product into
`product-source`; the helper checkout is only the research runner. It performs
no product mutation. Root owns publication and actual execution. No endpoint
repair or feature dependency change should be bundled into this diagnosis.
