# Session D on-demand tooling checkpoint

This is private prospective research tooling. It changes no product source and
does not claim a performance or correctness result. The tool source starts from
`8296a96a765ca69299c813faebf34803cc509bbe`, the corrected cache-study tool tree.
The old cache protocol, original zero-measurement compile failure, and corrected
cache run `48822051283` remain separate evidence.

## Frozen product scope

The new experiment compares common public-oracle parent
`f7ca67585c30881278bb97f2153fb146707bac0a`
(`08034138594034b3429e3634ae51eeb338bf970a`) with candidate
`c75287c813c0bd89055128c993192cf76de910c5`
(`51d8cd635cafd775f97609b33b158a21bdb2473c`). The parent contains A's production
`7b434a55b2d6718453ed5857234efed7c9eda8cb` plus common tests. The candidate is
the on-demand resource leaf, including the shared STOPPED/start fence and its
borrow-capture correction. It contains neither the separate cache candidate nor
the prior completion-count candidate. Results from those studies do not transfer.

Actual private correctness receipt identity is still a mandatory execution gate.
Until its original receipt hash is frozen, `load_protocol` and the CI entry point
must refuse execution. The preliminary `e97…` candidate had a real compilation
failure and is not the measured candidate. No product compile or benchmark was
run locally for this checkpoint.

## Measurement decisions

The approved protocol has 54 cases: 18 constructor/first-use cases with 24 pairs,
24 steady cases with six pairs and both five seconds and 10,000 ACKs, and 12
activation cases with 24 pairs. Cold denotes a fresh runtime/process; OS page caches are not evicted.
Every activation observation has a fresh runtime,
30,000 scheduled GETs at 5,000/s, and first/hot native-writing Lua events at two
and four seconds. All 1,728 AA cells must pass before any AB cell. Each AA primary metric must
pass its original bound for both the overall paired median and each order
stratum (parent-first and peer-first). Steady strata have three pairs each;
cold/activation strata have twelve each. This prospective strengthening inherits
the prior completion study's counterexample: opposite first/second effects can
cancel in a balanced overall median. It does not alter or rerun that older
study and does not reduce any sample count or tolerance. The extracted prior
case, original archive identity and independent audit hash are retained in
`lua-demand-controls/order-counterexample.json`; it distinguishes the directly
recomputed alternating-block contrast from root's raw-order review. Raw first-use
samples support paired median/min/max, not a first-event P99 claim.

Cold constructor→business-ACK chains use only monotonic/process-clock boundary
reads. They do not read `/proc` or format observation JSON before that ACK.
FUNCTION LOAD and first FCALL are both inside the first-use chain. Cold lifecycle
initial memory and cold phase memory are explicitly unavailable/deferred; the
actual first snapshot is timestamped after the business ACK. Cold TCP stdout
readiness sends no public PING/INFO and takes no readiness memory snapshot. INFO
verifies the owned PID only after the first business request. Native Embedded
calls do not construct an unused RESP request.

Successful activation cells retain every scheduled/send/ACK tuple. Ordinary I/O
or validation errors emit the verified prefix to the retained stderr once; the
hot request path does not write each sample to disk. A panic or external kill can
lose the final in-memory prefix, leaving only periodic count progress. Every
partial cell is rejected as incomplete and retained without a retry or a weaker
threshold. Failed observations are not a fault-performance experiment.

The complete-cell ledger includes construction, preparation, sample buffers,
histograms, serialization, normal close and durable reopen. The private prerequisite uses the original
`pr158.on-demand-resource-correctness.v1` receipt: complete status, eleven
positive exacts, the 98-byte negative, restored inputs and native codegen; no
synthetic top-level pass flag is inserted. Its waited-child CPU
total and inner process/phase CPU are alternate ledgers and are not added. The
controller's CPU is reported separately. Embedded memory includes driver samples;
it cannot be interpreted as isolated product allocation. TCP server and driver
memory are separate. No forced GC or allocator trim is used.

## Evidence and remaining gates

The current source proof checks the exact native Cargo release profile
(O3, ThinLTO, debug1, CGU1), all nine A server default capabilities, and identical
public oracle/configuration sources across the two immutable trees. Full build
verification will inspect real rustc invocations, Cargo artifact features/profiles,
same-rlib public-test inputs, and immutable measured ELF hashes. The old
CGU128/LTO-off environment is not applied. Five runtime rlibs and the measured
ELFs are retained in the eventual evidence package for independent rehashing.

`lua_demand_panel.py` stores each raw report in its own file. The global JSONL
contains bounded relative file references, hashes, process receipts and lifecycle
values; it never accumulates all 30,000-row tables in memory. A 270-minute global
budget limits work under the 300-minute job deadline, leaving time for bounded
cleanup and artifact preservation.

The local runner controls currently cover profile mismatch, ambiguous rustc
identity, global deadlines, original private-receipt identity, bounded file
references, zero-command readiness and deferred cold readiness memory. Their
stdout/stderr and exact source hashes are kept under `lua-demand-controls/`.
They are synthetic controls, not a Rust typecheck or an end-to-end product gate.
Rustfmt parsing passed. The independent analyzer passed 99 synthetic controls,
including all 54 valid case shapes, original private-gate schema, immutable
command receipts, deferred cold observation and both AA execution-order strata.
The runner passed 24 synthetic controls. These counts are complementary control
suites, not measured product observations. Full source-manifest checking belongs to the complete
Actions checkout; this sparse working tree updates only declared changed entries.

Next: await and independently audit the actual `c752…` private correctness
artifact; freeze its original receipt hash and the protocol canonical identity;
then hand the exact closed tool tree to session D/root for publication. No demand
measurement may precede that gate. Session A remains responsible for
any final product integration.
