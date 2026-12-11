# E FLAT cosine in-place normalization — incremental study

This is an incremental comparison of the scalar query-norm baseline
`5699fc94e7710cb2545d1ae94d2f4383583ff3f3` (tree `d05e67f35b9c7b5ce5c1282b85b9b94fae2ecf79`) with the
in-place coordinate candidate `8aa3052c902ba23257fcc59b21bb217742c8c6cc`
(tree `5da5ff82ad607e01e3f4b5200bdfd93af3a2825f`), whose sole parent is the baseline.
The candidate reuses the already owned query buffer for normalized coordinates.
This preparation contains no product execution or measured new benefit.

The exact 22-cell and two-case protocols are inherited from immutable research
commit `55bae966ce097f0d35f251edc27768e65172ee9f`. The original native driver, plans,
cluster correctness oracle, 16-member helper bundle and pure cluster checks
remain byte-identical. Changes are confined to source identity, the additional
sixth cosine test requirement, independent workflow/output identities, and
incremental-comparison metadata. This is not a retry of the original
`1395340ae7d4c9235f27a489a42c68c9feec4766 -> 5699fc94e7710cb2545d1ae94d2f4383583ff3f3` source pair.

The original scalar study's three-primary A/A failure in run48795292195 remains
prior-source evidence. It is neither removed nor credited to this new pair.
No workload, window, sample floor, schedule, threshold, timeout or control is
changed in response to that failure. The parent result audit preserves its raw
observations; no scalar-source panel is rerun by this workflow.

**Normal product CI48799029890 for exact8aa completed successfully before
publication.** `source-ci-prerequisite.json` records the actual source, final
job states and six cosine plus five selection named passes. Those tests ran
in the unoptimized profile; the default release job passed separately.
A separate optimized semantic job must execute all six cosine and five
vector-selection tests before either performance job. No measured improvement
or adoption recommendation is asserted here.

## Fixed finite timed panel

Every row is run for 5,000 ms per role, four balanced A/A pairs and then four
balanced A/B pairs. Every command/query reply is verified. A/A uses two aliases
of the same frozen baseline ELF. A/B uses independent exact source builds, the
same full feature closure and identical driver bytes. There are 22 timed cells,
176 A/A and 176 A/B process runs, and 1,760 nominal timed seconds altogether.
The original scalar protocol expanded its initial 20-cell proposal with two
exceptional-query controls before its first execution. This incremental study
retains all 22 cells exactly; it introduces no panel change.

| Cells | Entry point | Document source | Documents | Dimension | k | Operation |
|---|---|---|---:|---:|---:|---|
| 1–3 | Native, Embedded, TCP | Hash | 2,048 | 16 | 10 | FLAT FLOAT32 COSINE |
| 4–6 | Native, Embedded, TCP | JSON, three vectors plus null | 512 | 16 | 10 | FLAT FLOAT32 COSINE |
| 7–9 | Native, Embedded, TCP | Hash | 512 | 256 | 10 | FLAT FLOAT32 COSINE |
| 10–12 | Native, Embedded, TCP | JSON, three vectors plus null | 256 | 256 | 10 | FLAT FLOAT32 COSINE |
| 13 | Native | Hash | 1 | 256 | 10 | Singleton COSINE |
| 14 | Native | Hash | 0 | 256 | 10 | Empty index COSINE |
| 15 | Native | Hash | 512 | 256 | 10 | Unchanged L2 control |
| 16 | Native | Hash | 512 | 256 | 10 | Unchanged IP control |
| 17 | Native | JSON, three vectors plus null | 64 | 16 | 10 | Changed root write, refresh, exact query |
| 18 | Native | Plain KV | 4,096 keys | 32 bytes | — | Original changed-value SET/GET 50/50 |
| 19–20 | Embedded, TCP | Plain KV | One key | 32 bytes | — | Original changed-value SET/GET 50/50 |
| 21 | Native | Hash | 1 | 256 | 10 | Zero query, NaN distances, Legacy-path singleton cost |
| 22 | Native | Hash | 512 | 256 | 10 | Zero query, NaN distances, Legacy-path many-row cost |

The three ordinary controls intentionally retain their earlier frozen workload
definitions. Compare roles within a cell; their different working sets and
shard counts do not support a cross-entry-point speed ranking. The new panel is
specific to this new source pair. Earlier KNN, Vector, refresh, field, or
ordinary-storage observations remain intact and are not pooled or replaced.

The shared original helper files are copied byte for byte from the unchanged
`frozen-helpers.tar.xz` archive. Its 16 files preserve the prior workspace's
later continuation interfaces, whose `Study` constructor supports explicit
source refs, driver names and summary callbacks. The present evidence branch
also contains an earlier helper revision; that version remains untouched. The
unchanged archive and per-member manifest remove checkout-layout/version ambiguity
and include the exact cluster helper imports. No original helper bytes are
patched at runtime. The original cosine native source
is explicitly mapped to the new frozen harness's `native_driver.rs` slot; the
original native driver is retained separately for provenance. That driver was introduced by 55bae966 and is reused here byte for byte. Existing
`run.py`, `ci_study.py`, `build_drivers.py`, `service_driver.rs`, `plans.py`, and
cluster bootstrap/parser helpers remain byte-identical and hash-fenced. The
new wrapper does not edit any earlier harness or earlier results.

## Independent oracle and operation boundaries

The signed ±1 coordinate fixture uses dimensions 16 and 256. Their square roots
are exact integers, normalized coordinates and products are exact binary
fractions, and every sum is exactly representable in FLOAT32. If `m` coordinates
disagree, COSINE distance is `2m/d`, L2 is `4m`, and IP is `1 − (d − 2m)`.
The model counts sign disagreements instead of calling or reproducing the
product normalization loop. JSON document distance is the minimum across its
three valid points; the null element contributes no vector. The two zero-query
controls use a separately labeled retained legacy FLOAT32 scalar reference for
ordering by `f64::total_cmp`, sequence and key. They do not assume NaN payloads
or signs all compare equal. Runtime validation checks identities/order and
`distance.is_nan()`; expected legacy bit patterns are retained in the ready
record. Exact old/new NaN bit equality is enforced by the separate optimized
product-test gate. No invalid row is filtered or numerically smoothed away.

Adjacent inserted document pairs share points. Names run opposite to insertion
order, so ties exercise the documented local sequence/key ordering. The native
oracle assigns expected sequences from the ordered committed writes; it never
copies `document_sequence` from the index as its expected answer. Eight fixed
query vectors cycle throughout each process. The native driver checks count,
order, name, identity, sequence, exact distance bits, score/docscore,
payload/explanation. The new service plans check exact RESP2 count, ordered
keys, and projected distance bytes. They use the same independent integer
model. The process keeps source store/index and bounded validation state alive.

The update cell makes an actual JSON vector change on every operation, advances
the independent expected sequence, refreshes the index, and verifies a query
against a rebuilt exhaustive expected answer. Its measured unit is this entire
transaction and model verification; it is a maintenance/control observation,
not isolated query-kernel throughput. Model work is included and never
subtracted. Ordinary KV copies the prior checked changed-value workload.

## Three-primary correctness, separate from timed performance

One finite memory-mode run per source role and RESP protocol (2 and 3), each
with three real localhost primary server processes and ordinary cluster setup.
Hash and JSON datasets each have nine documents, three per primary; FLOAT32
dimension 16, signed coordinates. Queries cover k=1, k=3, k greater than the
dataset, a TAG filter, an empty filter, pagination, a second query, and an
inclusive VECTOR_RANGE boundary. Coordinator requests rotate across primaries.
Each query verifies complete count/key/distance replies and preserves expected
local candidate lists and raw command/reply traces. There are 64 planned
cross-node observations (2 roles × 2 protocols × 2 sources × 8 cases).

The routing model retains the prior proven structure: filter and sort each
primary's eligible rows by distance, local sequence, key; keep its local k;
merge by distance and key; apply global k and pagination. It does not invent a
global document sequence. Original cluster bootstrap and RESP parsers are used
without alteration. This is ordinary correctness, with no fault injection,
shared retry, exploit, or attack scenario. Fresh clusters are closed normally.

Memory-mode cluster coverage adds no durability result. Earlier accepted KNN
persistence evidence can be referenced with its exact scope; this candidate
still needs its own product correctness tests before performance starts.

## Acceptance, resources, and bounded execution

Keep the existing full closure exactly: core `fixed-clock,json,key-watch,
persistence,probabilistic,search,timeseries,vector`; server `default,
probabilistic,sentinel,timeseries,vector` at this historical product parent.
Record actual Cargo JSON, every source map, compiler identity, dependency
receipts, source commit/tree, driver and executable hashes. Same Rust 1.100.0,
O3, LTO off, debug 0, 128 codegen units, two build jobs. Two source roles build
serially at one absolute source path and freeze dependencies/binaries before
the next role. A new wrapper fence then verifies actual verbose compiler
commands for core, server library and server binary, including O3/LTO/CGU,
features, production/test mode, overflow and debug settings, and compiler/host
target. Missing or ambiguous actual command evidence stops before preflight;
requested environment variables alone do not satisfy this fence. Its separate
receipt leaves the original frozen build manifest untouched.

Run serially under the inherited coordination/runner lock; do
not overlap another session's build or performance workload.

Budgets are fixed before measurement: entire study 3,120 seconds (52 minutes),
each product build at most 660 seconds, each driver-link operation 180 seconds,
each timed panel 1,040 seconds, three-primary correctness 180 seconds. The CI job
must allow 55 minutes for upload/cleanup. These are nested caps, not additive
guarantees: two worst-case builds plus 1,760 timed seconds leave only 40
seconds for links, setup, correctness and output. Before A/A, require at least
1,980 seconds remaining (1,760 timed + 160 setup guard + 60 output); before A/B,
require 1,020 seconds. If those fixed reserves are unavailable, stop
and preserve the incomplete run; do not silently extend, auto retry, reduce
cases, shorten intervals, or relax gates.

The separate `cosine-inplace-semantics` CI job must pass the candidate's Search library
tests at O3, no LTO, 128 codegen units and the exact full core feature closure.
It must prove that the six cosine tests and five retained vector-selection
tests actually executed successfully, retain raw Cargo JSON, compiler output,
libtest output and source identity, and distinguish the `test:true` artifact
from benchmark libraries. Standard product CI must also finish successfully
before the research workflow is dispatched. The study job depends on the
semantic job and consumes its exact receipt; this separate gate budget does
not consume the 52-minute performance-study budget.

All cells run the functional preflight before A/A; cross-node checks occur
before A/A. Every A/A metric/cell must satisfy the original inclusive median
paired-ratio bounds: throughput and CPU 0.95–1.05, P99 0.85–1.15. Any failure
ends the run before A/B. Also gate TCP combined server+client CPU at 0.95–1.05;
retain both components and their counter resolution. No A/A bias subtraction,
trimmed pairs, retries, or automatic winner selection. Failure, timeout,
correctness mismatch and partial outputs all remain substantive evidence.

Report throughput, full latency histograms and sample counts, P99 intervals,
ready/measured RSS/PSS, primary CPU, separate TCP-client CPU and combined CPU.
P99 with fewer than 10,000 verified operations in any role/run is descriptive
only; no stable tail improvement claim. Meeting the floor is not a confidence
or stability guarantee. Native/Embedded CPU includes validation/model work;
TCP server and client are distinct scopes and combined explicitly. Memory is
process memory, including driver and allocator retention, not intrinsic object
size. Memory snapshots do not prove peak memory.

## Limits and explicitly unrun controls

This preparation has no product build, runtime result, or measured panel.
FLOAT64, Float16, BFloat16, Int8, U8, nonzero NaN/Inf queries, HNSW, high client
concurrency, persistent restart, TCP updating, and cross-node performance are
outside this 22-cell performance panel. Source tests cover applicable scalar
equivalence separately. Singleton/empty/L2/IP/update are timed on Native only;
their Embedded/TCP performance is **not run**. The signed-vector family is an
exact finite oracle, not a distribution-wide floating-point proof. Full source
review and product tests must address exceptional-query extra scanning before
any performance claim.

## Running and reviewing this new harness

Install these new files under
`research/pr158-session-e-20261211/cosine-inplace/`. The supplied workflow is a
research-branch workflow proposal; install it as
`.github/workflows/session-e-cosine-inplace-study.yml` only after review. It consumes
the exact two source refs already declared above. Existing study files and
product-branch workflows are not edited.

To generate only a declaration, immutable helper copies and exact RESP plans:

```sh
python3 research/pr158-session-e-20261211/cosine-inplace/cosine_study.py \
  --repo /absolute/path/to/repository \
  --output /absolute/path/outside/repository/new-cosine-inplace-plan \
  --plan-only
```

The optional `--frozen-helpers` argument compares an original prior workspace
against the same pinned bytes; the default uses the supplied archive and is
independent of a sparse checkout or an earlier helper revision. Every output
directory must be new. There is no resume/retry mode. Runtime requires
`--semantic-gate /absolute/path/to/passed/result.json`; `--plan-only` does not.

`cosine_semantics.py` is the isolated optimized-product-test prerequisite;
`cosine_study.py` coordinates the new pair while reusing the unchanged serial
builder/runner; `cosine_plans.py` and `cosine_native_driver.rs` define this new
finite workload; `cosine_cluster.py` supplies the 64 ordinary cross-node
correctness observations. `frozen-helper-receipts.json` identifies every
original helper and the new archive. `static-checks.json` records this incremental preparation
only; `reuse-provenance.json` links unchanged bytes to 55bae966 rather than
copying or relabeling its earlier review receipts. Python AST parsing, Rust formatting/parsing and plan generation
are not product compilation, type checking, tests, or performance evidence.

The companion cross-node performance panel uses the same original two cases
in a separate finite job and budget. Its observations must not be merged into the
22-cell single-node panel or these memory correctness results.
