# Completion: default-CGU1 paired service measurements, r2

This is a source-only measurement kit. It compiles nothing and does not modify a
product, the Rust drivers, their timed loops, or a previously frozen helper. The
artifact binding is a separate input added only after the actual build archives
have been verified. Missing, incomplete, wrong-source, or mismatched bindings
stop before a product process starts.

## R1 parser failure retained

R1 is preserved unchanged. Root found that its importer attempted JSON decoding
on every line of normal Cargo `-vv` stdout. Both actual artifacts contain 182
forwarded build-script lines in addition to their JSON records, so R1 would fail
before measurement. R2 accepts only the exact `[crate semver] cargo:...` (or
`cargo::...`) forwarded-line syntax, records count, line numbers and exact-byte
hashes, strictly parses the JSON records, and refuses any other non-JSON line.
An isolated pure-parser offline check covers both real streams and malformed or
unknown-line counterexamples. It does not import the runtime helper or launch a
product. All profile, metadata, rlib/ELF provenance, budgets and timed loops are
unchanged; only the measurement-owned labels/deployment paths advance to r2.

## Exact product and profile

The parent is the common-oracle commit
`ccc32529f1aac052365e6124f513c040d8d9c7ea`, tree
`aee6346a0875bde387e03df6e0795bc0b0681b0f`. Its production base is d349.
The candidate is `4b02be631d23fe9cd512c6e13bec2bc4e4bf0eb7`, tree
`f244193c8e700daf7a49a8c9872335916d0e4e6b`.

The candidate combines pending-count tracking with first-use Arc allocation.
It is not the old D count-plus-eager-Arc implementation. Neither old D results,
CGU128 results, nor LTO-off results establish this candidate's performance.

Both normal artifacts come from run **48849615216**, helper commit
`3e18f3e2c04a7880df5b69c3c3459895113a11eb`. The builder kind is exactly
`single-normal-cargo-completion-d349-default-r1`. It performs one normal Cargo
full-service lib+bin build followed by the five original direct driver links.
The checked-in release contract is Rust 1.100.0, O3, ThinLTO, debug1, and **CGU1
for both core and service**, with no service override or target-CPU tuning.

The importer requires the retained fresh normal Cargo stream, exact full feature
rosters, original 14-file builder identities, before/after normal-library
identities, all six ELF hashes, and actual verbose rustc command records for
core library, service library and service binary. It reruns only the immutable
log parser at measurement time, never Cargo or rustc. There is no marker removal,
test-ELF substitution, or fallback to older artifacts. The archive does not
contain every dependency rlib; its historical real build/link byte anchors are
preserved, rather than described as newly rehashed measurement inputs.

## Six complete independent jobs

| Job | Cases per block | Roles | Blocks | Cells |
|---|---:|---:|---:|---:|
| Lua Memory | 20 | 3 | 3 | 180 |
| Lua Write | 20 | 3 | 3 | 180 |
| Lua Sync | 20 | 3 | 3 | 180 |
| Ordinary Memory | 33 | 3 | 3 | 297 |
| Ordinary Write | 30 | 3 | 3 | 270 |
| Ordinary Sync | 30 | 3 | 3 | 270 |
| Total | | | | **1,377** |

Each job compares `p0` parent, `c0` candidate and `p1` parent. `p0` and `p1`
share the same imported ELF inodes and have equally long role paths. Every
case includes all three roles in each block. The inherited seed-158 ordering is
frozen separately for every job. Lua uses the original `random.sample` case
ordering; ordinary uses the original mutable-list shuffle. Cases or successful
prefixes from separate runs are never joined, and results from different CI
hosts/jobs are not pooled into paired estimates.

Lua inherits all original 20 cases, changing only the declared storage mode for
Write and Sync: EVAL/read, EVALSHA/SET-return-value and FCALL/read on TCP1, TCP4,
Commands and request; then KV/read and KV/write_read on those same four surfaces.
The shape is one 16-byte key, 32-byte values and pipeline16. KV/read is MGET;
KV/write_read is MSET followed by MGET. The single SET path remains the original
Lua EVALSHA/set_value case. No new script is invented.

Ordinary inherits all nine workloads in their original order:
`push, mixed20, mixed50, queue8, queue8192, get, set, nx_fail, hash50`.
Surfaces are TCP1, TCP4, Commands and request. The original exclusions remain:
queue8192 is Memory only; TCP4 excludes all three list workloads. Scalar shape
is 64 active keys per client, 32-byte values, requested key width8 and pipeline16.
The owner prefix can make the effective key longer, exactly as in the old driver.
TCP4 explicitly uses the same 64-key/32-byte shape, not the runner's larger
optional defaults. No Native-only or feature-combination matrix is added here.

For both families: 500ms target, at least 1,000 batches **per client**, maximum
60,000ms, original 10,000,000 batch ceiling, three blocks, seed158, original
120-second protocol/subprocess timeout. Four clients remain four even on a
small CI runner. The server's actual CONNECTION_LIMIT is
`max(clients + 1, len(service_cpus))`; the extra slot covers the readiness probe.
This parameter is not a worker-count override.

## Prospective WAL budget correction

The previous ordinary panel retained 17 short Write/PUSH cells: every one reached
the 1GiB-derived cap of 1,306 batches before 500ms. Their exact diagnosis is
copied in `budget-reference/`; the original raw data are not edited or relabeled.

The new common budget is **4,096MiB per cell** for every role and both families.
The original bounds functions are unchanged. With 32-byte values, PUSH is
charged 819,200 bytes per batch plus 288 setup bytes and four warmup batches.
The cap therefore rises from 1,306 to **5,238**. The fastest retained short cell
completed 1,306 batches in 0.186642342s: at that observed rate, 500ms needs 3,499
batches and the new cap corresponds to 0.748570s. This is a prospective budget
choice using a different source/profile observation, not a prediction of this
candidate's measured speed or proof that a new run passes.

Lua retains its original 256MiB request-byte cap per client. Exact one-key RESP
length arithmetic gives at least **126,144 batches** for these 20 shapes. The
4GiB WAL calculation, including setup, SCRIPT/FUNCTION preparation, first call,
four warmup batches and four-client sharing, permits at least **62,597 batches**
per client in durable jobs. `case-budgets.json` freezes each calculation. Actual
request bytes, WAL size, sample count and time flags are still checked afterward.

Neither runner is allowed to turn a budget-limited short run into a successful
performance observation. A zero runner exit with any false time/sample flag
still makes the overall job incomplete and retains the records. There is no
automatic retry, budget escalation, duration reduction or selective cell removal.

Disk is checked **after** both exact artifacts have been downloaded and expanded.
Only one live storage directory is used at a time. Normal failure preservation
can briefly copy that directory before deleting its original, so durable jobs
require another 8GiB for two 4GiB WAL copies, plus 2GiB for histograms/logs and
other evidence. Memory jobs require the 2GiB evidence reserve. Actual imported
and compressed bytes and free space are recorded. Role aliases and final raw
preservation are hardlinks on the same filesystem. The sparse helper checkout
avoids expanding unrelated historical research files. Insufficient disk fails
before the first measurement; it never shrinks the declared budget silently.

## Denominators, phases and correctness

All Rust workload bytes and both timed loops are unchanged. Ordinary PUSH still
times its reset DEL but reports 32 LPUSH operations per batch. Queues retain
their original 64-operation batches. Lua reports units, outer commands and bridge
calls separately: KV/write_read has two outer commands per unit, whereas a Lua
invocation has one. None of these denominators is changed into a more flattering
metric.

P99 is the pooled nearest-rank **whole-batch** latency, with the original
histogram upper-bound algorithm and reply checks inside the timed batch. It is
not per-command latency, and 1,000 samples is a reporting floor, not a confidence
guarantee. All client histograms and summaries remain available. TCP4 throughput
uses the inherited coordinator wall interval; single-client throughput uses the
driver interval. No new monotonic start/end instrumentation is claimed for the
ordinary runner.

Lua retains ordinary setup/prepare_ready, SCRIPT/FUNCTION loading, first
invocation (or four-client cold wave), warmup, steady state, final verification,
driver exit and durable reopen. Its five resource snapshots and exact protocol
are retained. Each fresh cell supplies one cold observation; this does not
produce a cold P99. FCALL additionally checks the reopened function definition.

Every successful cell requires correct replies, complete final data, the original
count/time thresholds, successful driver waits and the exact histogram count.
Write and Sync retain their distinct native WAL contracts. TCP4 uses the original
write-group/sync-group modes. Embedded reopen follows normal driver exit; TCP
reopen follows the explicitly recorded service SIGKILL. This is an ACK/reopen
check, not a physical power-loss simulation. Lua reopen's original successful
`check_output` wait is evidenced by its retained exact JSON and stderr, rather
than a fabricated extra exit-code record.

## CPU, topology, isolation and failures

Each job records its actual Linux affinity set and SMT topology. The first half
of available logical CPUs is used for service/embedded work; the disjoint second
half is assigned round-robin to TCP clients. The launcher records the actual
service leader mask. Driver masks are enforced by the unchanged preexec syscall;
there is no new independent sampling of every thread's affinity. A job with fewer
than two available logical CPUs refuses to run.

TCP CPU/RSS/PSS cover the service process; embedded Commands/request include the
driver. These are not the A default-global helper's all-process CPU accounting.
No whole-host exclusivity, physical-core count, or equivalence to historical 4+4
CPU experiments is assumed.

The previously reviewed owned-group supervisor is copied unchanged. The runner
and launcher create no nested sessions. Signals target only the owned unreaped
leader; after reap only group absence is checked. Unknown quiescence stops raw
traversal/hash/preservation and leaves only the top receipt and already-frozen
inputs eligible for upload. Successful and failed complete raw prefixes are
otherwise preserved. There is no acceptance decision in this kit: both `c0/p0`
and `c0/p1`, all per-block adverse outcomes, and the exact-ELF `p1/p0` distribution
must be reviewed after actual completion.

## Reused and new interfaces

* `builder/`: all 14 files copied byte-for-byte from the successful artifact
  builder; manifest validation uses this exact source set.
* `ordinary/`: the four previously reviewed unified adapter files, byte-identical.
* `lua/`: the existing explicit-budget Lua launcher, byte-identical, and runner
  with only its builder import, comparison explanation and measurement schema
  changed. `run_cell`, `bounds`, `snapshot`, all timed work and cases validation
  are unchanged.
* `frozen-original/`: five exact original files used by the Lua reader; no execution
  of their builder is requested.
* New narrow glue: default-only artifact import and paths-only localization,
  one six-job coordinator, predeclared mode/cap/order data, and strict raw
  post-verification. The ordinary verifier is inherited with explicit cap checks.
  No generic experiment framework or feature plugin machinery is introduced.

Counterexamples rejected by construction include an old CGU128 artifact, another
source/tree, missing first-party fresh compilation, changed normal features,
wrong ELF/hash, false A/A identity, changed workflow copy, unresolved artifact
binding, incomplete order, missing histogram, short sample/time, WAL overflow,
failed final state/reopen, unexpected exits or unproven process cleanup.

## Publication and actual binding

`publication-files.json` lists every frozen helper destination and the second
identical active workflow destination. Both copies must be published. The pending
template is documentation only and is never accepted at runtime.

After actual artifact verification, add `artifact-pins.json` at the helper root:
schema `pr158-completion-default-artifact-pins-r2`, `complete: true`, the exact
`source-pins.json` SHA256, and `products.parent` / `products.completion` containing
the real artifact ID, tar SHA/bytes, top manifest SHA, ordinary manifest SHA and
ZIP SHA/bytes. This separate binding file does not mutate the frozen source kit.
Record its identity and deployment row in a new binding receipt. The workflow
downloads the fixed run and artifact names; runtime independently verifies the
exact extracted tar bytes and inventories. The ZIP pins describe the separately
verified GitHub download provenance, not a second ZIP rehash after the download
action has already expanded it.

The workflow has six independent jobs, no fail-fast cancellation, a 70-minute
owned-run deadline and a 90-minute job timeout, leaving time to preserve/upload
failures. Only root publishes or executes it. No compilation, product execution,
benchmark, or acceptance occurred during preparation of this source kit.
