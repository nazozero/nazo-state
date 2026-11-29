# A falsifiable multidimensional hardware cost model

Issue #32; Rust 1.100.0 / Edition 2024. This model separates algebraic feasibility,
executed software work, physical resource demands, and observed service time.
The current executor supplies exploratory timing and software evidence only;
physical coefficients and PMU-based causal explanations remain uncalibrated.

## 1. The object being costed

An operation is a semantic contract plus an execution graph G. Vertices represent
address discovery, comparisons, arithmetic, memory accesses, allocation, and
publication/validation. Edges represent data, control, address and memory-order
dependencies. The graph must include obtaining a witness or plan; a theorem that
a short witness exists does not provide its runtime address or construction.

Associate the execution with a vector, rather than a universal score:

```
W = (logical information retained, read/write address supports,
     actual source loads/stores/atomic operations, dependency depth,
     full-key bytes examined, survivor transfers and native representation bytes,
     immutable tables, live metadata, scratch and heap payload footprint,
     allocator calls/requested bytes, retries, lock/wait work,
     PMU cycles/instructions/branches/misses when available,
     per-operation and completion-time observations).
```

These coordinates use different units. A source load can compile away or become
multiple instructions; a changed address line may already be privately cached;
a pointer move does not move its pointee; an atomic store can lower to a machine
read-modify-write. The compiler receipt in `evidence/atomic-lowering.json` records
SC `store` as `xchgq` on the exact current compiler/target. Source RMW counts must
therefore never be substituted for retired atomic instructions.

For an admitted machine/regime, let D(G) be the dependency critical path and let
Wr be demand on resource r with sustainable service rate Br. An idealized lower
envelope is

```
T_envelope = max(D(G), max_r Wr/Br).
```

This is a modeling discipline, not an exact CPU equation. Out-of-order overlap,
queueing, front-end limitations, cache residency, sharing and speculative work
must be represented by measured demands or explicit conditional residual terms.
Do not sum overlapping cache stalls and bandwidth time as independent penalties.
Waiting, scheduling and contention need their own observations; changing the
workload changes the relevant regime. A weighted address-support optimum is an
exact theorem about its stated objective, not a calibrated prediction of T.

## 2. Hardware mechanisms, minimal discriminators, and mathematical feedback

| Mechanism | Small executable discriminator / observation | Remaining mathematical question |
|---|---|---|
| Cache lines and write ownership | Observed address maps, actual slot strides, same-request word/line policy, packed/padded atomic controls; host PMU misses/RFO/HITM later | Can legal equivalent representations minimize unions of physical supports while preserving query and publication coverage? |
| SIMD and front end | Equal exact keys of 8/32/128/1024 bytes; ordinary equality versus an explicitly inhibited scalar control; inspect code generation before calling it SIMD | Can the representation expose independent fixed-width comparisons without losing exact arbitrary-key equality or introducing fingerprint-only semantics? |
| Branch prediction | Random/hot/miss traces and branch PMU events when available; keep exact request sequence | Can a finite request quotient replace search/branching while charging its immutable table and decode instructions? |
| Out-of-order execution and memory-level parallelism | Eight dependent loads versus eight independent streams, identical declared load count and footprint, different address order | Can an exact decoder reduce dependency depth, even if total scalar reads stay fixed? |
| TLB and page footprint | Record allocation/page geometry; host-specific TLB/page-walk events after admission | Does padding or metadata removal reduce interference only by increasing page working set? Can closed local states occupy fewer independently translated pages? |
| NUMA | Requires actual nodes, CPU placement and verified page placement; unavailable here | Can updates/query supports be partitioned by ownership without duplicating information required by arbitrary future operations? |
| Coherence and atomics | SC local-seal/direct-atomic/lock controls, exact source traces, per-worker roles, compilation receipt; RFO/HITM remain null | Which shared validation/publication footprints are forced by semantics, and which can a new coverage theorem remove? |
| Allocation and native values | Separate real allocator census; Box ownership versus real inline non-Clone payload widths | Can witness discovery and legal movement be expressed with bounded local state, without lifetime violations or cloning? |
| TTL and transactions | Mutex/native control with clock after protection; two-key mutation under one protection interval | Which future observation/update language permits sharing, and what split/publication information is mandatory when lifetimes or keys diverge? |

The existing TTL control uses future deadlines: it observes eligible-read clock
cost, not expiry, renewal, asynchronous destruction or transactional expiration.
No original candidate here inherits those engine properties by comparison with
that control. The dependency-stream control has different traversal orders and
does not isolate all prefetch/residency effects by itself.

## 3. Calibration protocol

1. Admit an actual exclusive physical allocation under `EXPERIMENTS.md`, with
   cache/SMT/NUMA/frequency/IRQ evidence and event encodings for that host. Logical
   affinity alone cannot establish this premise.
2. Freeze source, compiler, flags, binary, representation sizes and exact request
   traces. Run calibration and candidate kernels in randomized order. Preserve
   all runs and anomalies. Throughput, timer-heavy tails and allocator census
   use distinct passes.
3. Measure raw per-thread events with enabled/running durations. Event names
   and meanings are host-specific. Generic `cache-misses` is not a level-specific
   or coherence event. Do not replace unsupported counters by estimated zeros.
4. Fit only declared conditional models, for example privately owned versus
   reader-shared update lines, or bounded resident versus memory-spanning state.
   Keep coefficients with units and uncertainty. Do not use a line penalty to
   hide an independently expensive witness search.
5. Hold out sizes, key lengths, request mixtures or worker placements from the
   fit. Test ordering predictions and error, not just fit quality. A reversal is
   evidence to refine the representation/DAG/model, rather than delete the run.
6. Move the failure back into a proof obligation and implement the smallest
   exact new construction. Revalidate semantics before timing its new source.

In this executor step 1 is blocked and the generic cycle event returns ENOENT.
Consequently this project has **not fitted physical line/NUMA/coherence weights**.
The seal alpha=1, beta=3 policy is a declared mathematical objective. The current
calibration kernels are executable discriminators and exploratory evidence, not
estimates of a universal hardware cost function.

## 4. Two feedback examples already executed

The C1 seal experiment reduces modeled written-line support while increasing
source SC stores and generic selection work. The mathematical response is the
C2 sufficient-statistic and candidate-dominance proof in `theory-seals.md` §6:
it preserves the exact canonical optimizer choice, including equal-cost ties.
This isolates selection work without changing its publication or physical trace.

The #26 runtime line optimizer searches safe successors on each request. The
response is a finite request quotient and compiled controller, with explicit
read-only table space and address phases. Its bounds are derived from the exact
closed family; global unrelated-block discovery is still charged and unresolved.
The #28 fixed cycle also revealed a workload failure: repair settles to almost
zero. `marked-churn` now forces two actual survivor moves every cycle, preserving
the logical map/capacity between cycles. This is a new workload discriminator,
not an algorithmic speedup obtained by changing an old measurement silently.

## Primary hardware references

- Linux CPU isolation: https://docs.kernel.org/admin-guide/cpu-isolation.html
- Linux perf ABI: https://man7.org/linux/man-pages/man2/perf_event_open.2.html
- Linux perf security: https://docs.kernel.org/admin-guide/perf-security.html
- Linux false sharing: https://www.kernel.org/doc/html/latest/kernel-hacking/false-sharing.html
- Intel architecture/optimization manuals: https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html
- Intel Top-Down analysis: https://www.intel.com/content/www/us/en/docs/vtune-profiler/cookbook/2025-4/top-down-microarchitecture-analysis-method.html
- LLVM atomic code generation: https://llvm.org/docs/Atomics.html

These establish measurement and architecture terminology. Local source-bound
receipts establish what this project actually executed. No manual table is
substituted for an unavailable host measurement.
