# Independent C1 measurement audit and C2 minimum-maintenance review

Date: 2026-11-29 (Asia/Shanghai). Reviewer: `visibility_lifetime`.
The reviewer did not author the benchmark runner, measured engine implementations,
or C2 cached-minimum change. This audit executed arithmetic/hash/disassembly
checks, not another timing campaign. All observations remain exploratory under
#35's blocked physical admission.

## 1. Exact inputs and decision

- Engine/source C1: `ab9e82515015ee72a8666e3de815ec739bd75397`.
- Internal runner checkpoint: `d386cc4e1c3e10f3c5dc1ff1e0e9d17c93b6021a`.
- C1 data: `hardware/results/c1-internal/`, `c1-candidates/`, `c1-references/`,
  `c1-external-summary.{json,csv}`, and `c1-resource-corrections.json`.
- Assembly receipts: `hardware/codegen-c1{,-internal}.json`.
- C2 `prototype/src/map.rs` reviewed at SHA-256
  `0fc5bb0b6202fa243810307b973ff9c7eccc9495710124c2897b220c383782d7`
  before its source checkpoint. Later commits must bind these bytes explicitly.

**Decision:** C1's recorded arithmetic and source/binary bindings pass the
independent checks below. They do not establish an overall performance win.
C2's incremental cached-minimum maintenance is correct under the existing exact
cell-minimum invariant and caller-held region exclusion. No additional semantic
counterexample was found; the existing mixed-model tests already target these
state transitions, so no optional duplicate benchmark/test was launched.

## 2. Recomputed evidence

The audit loaded every JSONL row and independently recomputed medians/ranges
from its raw operation time, rather than trusting the saved summary.

| Check | Executed scope | Result |
|---|---:|---|
| Recorded source hashes versus `git show` of each manifest commit | 92 bindings, including repeated files across campaigns | All match |
| Internal runner hash | 1 | Matches runner checkpoint |
| External PMU/admission receipt hashes | 2 | Match retained admission JSON |
| Row order versus frozen manifest order | 129 rows | Exact |
| Before/after executable binding and successful exit | 84 internal + 45 external | All accepted; no timeout |
| Elapsed/count or success/elapsed arithmetic | 129 rows | Matches, float tolerance `1e-14` |
| Internal summary cells | 28 conditions × 4 fields = 112 | Exact medians/minima/maxima/counts |
| External summary cells | 15 conditions × 9 fields = 135 | Match recomputed time/rate/endpoint-memory/CPU fields |
| Equivalent-stream checksum groups | All internal workload/repetition and external workload/repetition groups | Equal across available variants |

There are 84 internal rows: seven workloads × four implementations × three
repetitions, all at 4,096 scalar keys, 16 shards and logical CPU 0. External rows
are 27 candidate runs (three variants × three workloads × three repetitions)
plus 18 reference runs (Baseline/Kevy/Valkey × read/mixed50 × three repetitions).
Every external row has 200,000 successful operations and zero reported errors;
its worker checksums sum to the enclosing report checksum.

Internal checksum controls are: miss 0; read/prepared 1,024,128,519;
renew-early/late 500,000; sparse-expire 20,000; tx2 2,048,312,070. External read
and live-TTL checksum is 60,800,000. Mixed50 checksums by repetition are
30,261,680; 30,403,648; 30,334,944. These establish equivalent observable sums
for these traces, not complete final-state identity or general linearizability.

Data hashes recomputed by this audit:

| File | SHA-256 |
|---|---|
| `c1-internal/runs.jsonl` | `354c25d5fce4057d6f7dc0690f97559f82791945b228069908eca45f7f6d4bbd` |
| `c1-candidates/runs.jsonl` | `efe4088197bc9a87bf38c34f3f82eb7cb78e2f4bff3c3cfab17555127d9a9fb6` |
| `c1-references/runs.jsonl` | `4c2ce49798f562d9f1553cb16f000807bdd1b2b01ed5a72a1d294284ae529b1a` |

Both actual C1 executables were still present at review time and matched the
saved hashes:

- Internal: `210af267f202f68966bf5c11706642b934913d459cd3eef8e68f35cf691a531c`.
- External: `3ac39b7d9e40479e78fd38a055cf623fc4730388e97e5c83151a61a00b7fc615`.

## 3. Code-generation receipt verification

`objdump -d -C --no-show-raw-insn` on the matching C1 binaries reproduced all
26 external worker instruction excerpts and all six replacement excerpts.
Ten additional internal addresses were independently inspected, for **42
selected instruction bindings** in total. These include actual lock cmpxchg/xadd,
exact-key comparison, native value load, conditional clock call, normal locator
call, renewal, live record stores, minimum repair, allocation/copy and freeing.

The external shared locator is labelled `false,true` by linker code folding;
the measured joint worker calls the same valid machine body. This does not
indicate a wrong runtime variant. Shared read code is also a reason not to
attribute small non-TTL read differences between those variants to the fused
minimum representation without stronger evidence.

This confirms that selected intended work survives optimization in the actual
measured loops. It is not an exhaustive machine-code proof and supplies no
retired instruction, cache-miss or coherence counts. LTO-elided atomic failures
from prior rounds are not reused as accepted evidence.

## 4. What the C1 numbers actually support

Median amortized nanoseconds per declared operation/cycle, independently
recomputed from three complete runs:

| Internal workload | Baseline | Joint | Route + cached min | Joint + cached min |
|---|---:|---:|---:|---:|
| read | 74.618 | 103.057 | 126.515 | 123.075 |
| miss | 69.130 | 92.753 | 114.237 | 95.824 |
| prepared | 56.851 | 59.315 | 74.374 | 55.250 |
| renew early | 209.707 | 255.725 | 222.671 | 280.410 |
| renew late | 179.084 | 243.915 | 226.262 | 314.443 |
| two-key atomic transaction | 368.176 | 447.210 | 440.150 | 706.436 |
| expire + sweep + reinsert cycle | 3,847.110 | 3,942.982 | 2,870.458 | 2,588.773 |

The uncached joint candidate is slower than Baseline on all seven C1 median
comparisons. In sparse-expire, both explicit-minimum controls beat the joint
candidate. This is a useful discriminator against assuming smaller descriptor
metadata automatically reduces the complete path. It does not disprove the
representation theorem or every possible implementation of its family.

External byte-operation medians:

| Implementation | read ns/op | mixed50 ns/op |
|---|---:|---:|
| Baseline, C1 inherited enum adapter | 80.895 | 89.644 |
| Joint | 52.944 | 70.722 |
| Joint + cached min | 51.432 | 72.619 |
| Route + cached min | 53.033 | 67.424 |
| Kevy Embedded | 66.229 | 129.975 |
| Valkey, TCP depth one | 13,687.147 | 15,674.744 |

These apparent external advantages are not an algorithm-wide conclusion:

1. C1 Baseline uses the inherited `NazoStore` enum supporting several modes,
   while candidates use a monomorphic volatile wrapper. The recorded workload
   result is valid, but wrapper-shape work is confounded with engine choice.
   C2's direct volatile Baseline adapter is an appropriate stronger control.
2. The external native variants use `RandomState` seeds per process; the internal
   scalar screen deliberately uses the same deterministic standard hasher. The
   two screens also differ in key/payload types, adapter code and trace loops.
   Their absolute times cannot be subtracted to infer one component's cost.
3. Kevy uses its `get_with` borrowed-value public path, not an artificially
   cloning GET. It has manual physical maintenance, while live reads retain its
   clock behavior. The shared byte observations are matched; arbitrary native
   ownership, callback/transaction semantics and recovery are not compared here.
4. Valkey includes client/RESP/TCP/server cost at pipeline depth one. A native
   embedded access advantage over this deployment path does not prove a better
   data structure. The parent and server inherit the same logical-CPU placement;
   this is not an isolated server-only or throughput-saturation comparison.
5. `ttl_read` has candidate-only C1 rows. Deadlines are intentionally far in the
   future; those rows do not test expiration, cleanup, renewal or durable TTL
   equivalence against reference engines.
6. Internal Baseline has no TTL-only API. Its renewal control copies a scalar
   value through ordinary update. This is comparable scalar logical behavior,
   not evidence for a native-payload zero-copy advantage or a joint-cell gain.

All 129 C1 rows have latency `null`: they are throughput passes. P95/P99/P99.9
cannot be inferred from amortized nanoseconds, three-run ranges or inverse
throughput. The large run ranges (for example joint read 92.887–207.674 ns;
Kevy mixed50 91.629–258.175 ns) also rule out treating these medians as precise
portable constants. No run was discarded in the recomputation.

## 5. CPU, RSS and PSS scope

The retained resource-correction note is necessary and mathematically reflected
in the external summary. The generic wrapper's sampled process-tree memory
missed fast native steady state and failed to enumerate the Valkey child on this
guest. Its original raw fields remain, but must not be used for total-memory
ranking. Some reported values near 120 KiB are plainly initialization samples,
not the measured engine's steady resident size.

The accepted external memory statistic is independently recomputed as:

`max(client_before + server_before, client_after + server_after)`

for each run and metric, then the median of those three run values. The server
term is present for Valkey and absent for embedded runs. These are **two endpoint
observations**, not true peak memory. Summed RSS double-counts shared mappings;
PSS apportions them according to the kernel's accounting. Neither includes an
independently observed physical-host allocator/cache/domain cost.

External timed CPU comes from explicit before/after `/proc` tick counters with
0.01-second resolution. Native phases are often about 0.01–0.025 seconds, so
reported mean cores above one can be quantization artifacts. No CPU-efficiency
ordering is justified by these short phases. Wrapper `wait4` CPU and wall time
cover initialization/teardown and waited descendants; they are a different
scope and cannot replace the in-phase counters silently. Internal wrapper
resource fields similarly must not be described as per-operation CPU cost.

The admission receipt reports working logical affinity and software clocks,
but hardware events fail with ENOENT, physical CPU backing/topology/isolation is
unverified, and NUMA placement has no receipt. No zero miss/coherence claim can
be substituted for unavailable values. The audit preserves #35 as blocked.

## 6. C2 cached-minimum change: independent proof review

Let `m` be the exact cached minimum of the cell before a change, with `None`
meaning infinity. Only one stored deadline changes from `old` to `new` per
call, and the same region guard excludes concurrent changes.

`update_minimum(index, old, new)` is correct by exhaustive mathematical cases:

- If caching is disabled, it cannot change semantic state. If old==new, the
  previous exact minimum remains valid.
- If new is finite and earlier than m (or m is infinity), new is the exact new
  minimum: every unchanged owner was at least m.
- Otherwise, if old is finite and equals m, the old witness may have ceased to
  witness the minimum. Recompute the actual cell minimum after mutation. Ties
  may make this conservative scan unnecessary, but cannot make it wrong.
- In the remaining case, an unchanged owner still witnesses m and new is no
  earlier, so preserving m is exact.

Insertion applies the same minimum-of-old-and-new identity after placing the
owner. Removal refreshes only when the removed finite deadline equals the
cached minimum; removing an infinite deadline cannot change a finite minimum,
and an all-infinite remaining cell still has `None`. Rehash starts with empty
minima and reinserts every same native owner, so reconstructs the exact values.
Descriptor movements caused by continuation or pair-order repair do not change
the multiset of deadlines in that cell.

Sweep's cached local variable is also sound: if a cell is not due, nothing in
that cell is changed, so its first minimum remains the right contribution to
the next region bound. If due, removal completes and the cell minimum is read
again. Removing a record can rotate routing descriptors in preceding cells,
but does not move native membership between cells or change their deadlines;
previous next-bound contributions therefore remain valid.

This is a conventional exact-summary invalidation optimization, correctly
applied to the matched control as well as the candidate. Improving the control
is required for a fair discriminator, not a separate original-algorithm claim.
C2 measurements must use their new source/binary bindings. C1's full-scan
timings must not be relabelled as this new implementation.

## 7. Next acceptance boundary

The selective joint-witness update and packed explicit-metadata controls need
their own fixed source review and matched execution. In particular, a compact
explicit argmin can avoid scans on ties by tracking which witness was removed;
a scalar cached minimum cannot tell that without additional evidence. This is
a legitimate representation-versus-maintenance comparison, not permission to
weaken key identity, borrowing, transaction or TTL semantics.

No production merge approval, full-engine superiority, hardware-isolation
receipt, persistent-media performance result, or tail-latency conclusion is
issued by this audit.
