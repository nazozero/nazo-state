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

Actual private correctness and independent original-artifact audit receipt
identities are both mandatory execution gates. The candidate's dedicated run
`48827854234` completed successfully. Independent audit run `48836224319`
verified 857 checks with no findings, 567 source inputs, all eleven positive
exacts, the 98-byte negative, and both actual ELF hashes. Its original producer
receipt is SHA256 `feb44f2c01d0d6fb1949f7381dc7dc61c027fce853d14a07e6b9c33949b95fba`;
its original independent receipt is SHA256
`1959091c0b4ca6e78017b5ff1d072a9503cd043b1b1d472901f13b2bf507fd4f`.
Both files were copied directly and their hashes/bytes rechecked before the
study's preflight accepted them. The complete protocol is now frozen with
canonical SHA256 `36d61da03bdc14f3827687b8d34282173dbc319417ca6b4a49e282bf813a8cfd`.
`load_protocol` and the CI entry point reject any other protocol or receipt
identity; freezing the prerequisites does not substitute for the study's
optimized common-oracle and all-case AA gates.
The preliminary `e97…` candidate had a real compilation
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

Before any product is launched, the runner reads each allowed CPU's guest sysfs
package ID, core ID and sibling list. The original text, byte count and SHA256
are retained alongside the parsed mapping. The last complete observed
`(package, core)` group belongs to the TCP driver; every other group belongs to
the server (and to the Embedded driver/runtime). Allowed siblings never cross
roles, even when CPU numbers are interleaved or the affinity excludes some
siblings. Fewer than two groups produces a retained preflight failure. This is
isolation in the guest's observed topology, not evidence of exclusive physical
host cores. The old completion/cache partitions and results remain unchanged;
the old completion order effect is not attributed to SMT as a proven cause.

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
synthetic top-level pass flag is inserted. The independent audit must name the
same producer receipt, exact source/tree, eleven tests and both test ELF
hashes/codegen. Both original receipt files are retained without repackaging.
The study's waited-child CPU total and inner process/phase CPU are alternate ledgers and are not added. The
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

After checkpoint `51c6b921af9e615be577d39f049e383827a318f9`, ten targeted
private-audit/producer controls and ten targeted topology controls passed. The
first audit-control fixture attempt failed because its expected and observed
test-name arrays shared one Python list; that raw failure and the corrected
receipt are retained, alongside the successful follow-up. These additions do
not silently refresh the older full-suite source hashes. The analyzer also
requires panel identity to equal the completed build identity and rejects
standalone AB acceptance: final AB validation must reconstruct the original AA
and AB in the same invocation. Cumulative waited-child CPU must be continuous
between cells in one collector, so prior cells cannot be charged again.

The first actual private-proof readback rejected an overly strict comparison
of two differently shaped codegen objects: the independent original contains
the flags directly, while the producer original wraps identical flags alongside
its feature list. The raw rejection and a compact schema comparison are
retained. The corrected binder compares all flags to the producer's `flags`
member and keeps the separate full-feature gate. Neither original receipt was
rewritten, and no product or measurement ran during this correction.

After the final protocol/source freeze, one complete light-control pass accepted
all 134 analyzer tests and all 43 runner tests. All 210 recorded control input
source hashes remained equal before and after that pass. The original two
receipts passed both independent validator implementations, and native Git
source proof confirmed the exact production base, both common test trees and
the 39-path candidate scope. The raw logs and source receipt are retained under
`lua-demand-controls/final-freeze-*`; the direct final gate/source readback is
`lua-demand-controls/final-frozen-preflight.json`. These are preflight tool
checks, not product tests or performance samples.

Next: hand the exact closed tool tree to session D/root for publication. The
isolated runner must compile the actual native profile, execute both common
public exact tests on each arm, complete every AA case and every order-stratum
gate, and only then begin AB. Keep all failures and partial reports without a
retry or relaxed threshold. Session A remains responsible for any final product
integration.
