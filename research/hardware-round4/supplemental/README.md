# Pinned predecessor hardware screen: #24, #27 and #29

This small screen makes earlier executable constructions measurable without
waiting for a complete state engine. It compares **exact, explicitly bounded
algebraic operations**. These are sequential prototypes, not engine benchmarks.
The source manifest fixes predecessor commits and SHA-256 digests. The export
script preserves each predecessor file byte for byte and only appends a thin
wrapper to modules whose APIs were private. It never checks out or edits those
researchers' branches.

## Operation contracts and controls

| Issue | Candidate | One measured operation | Same-semantic control and limit |
|---|---|---|---|
| #24 | Original `CyclicProduct`, current-state sparse low/high defects | Equal XOR delta to one factor's paired low/high positions, then one exact full length-`2q` cyclic product coefficient in 64 independent GF(2) lanes | Full `x,y` arrays, same paired update, direct XOR/AND convolution. This is a simple correctness/mechanism control, not the best mature algorithm. |
| #27 | Original gain family, a fresh `Code::plan` followed by `Plan::read` | Point update of raw symbol and its two hints, then recover a target while target plus two additional raw symbols are unavailable to the decoder | Same raw/hint encoding and update, subtract all available raw contributions from **all hints**, then solve the three unknowns by GF(256) Gaussian elimination. This all-hint decoder is deliberately simple and is **not** a best mature decoder. |
| #29 | Original two-word `pair_clock` | Insert an event in the alternating two-chain family; compute the union and intersection of two retained principal ideals and test one retained event in each | Original `frozen_cuts` dense and run-index representations, same events and queries. Full prior event histories remain stored. They retain their original snapshot/index bookkeeping. This compares these specific representations, not every possible width-two algorithm. |

For #24, the paired-equal update is **the original model's favorable update
family**: both full logical values change and the low-XOR-high support remains
unchanged. The implementation supports arbitrary point updates, but this screen
does not measure support churn. Current supports are either 2 defects per factor
or a fully dense `q` defects. There is no history log, convolution
approximation, lossy value representation, or reduction of the logical output.
Initialization constructs nontrivial random high values and nonzero defects.

For #27, unavailable raw symbols are a decoder-access condition after the
point update; the writer may update any logical symbol. The candidate's
original assertions enforce that it reads no forbidden raw value. The control
also excludes all three unknown raw symbols. The independent oracle reads raw
values **only outside the measured decoder**. All selectors, GF(256) work and
temporary allocations remain inside the measured operation. The scale is
`H=3,8,16`, with `L=H(H-1)` raw symbols. No claim about the exceptional `H=4`
optimality question is inferred.

For #29, event 0 and event 1 have no parents, and event `e >= 2` has parent
`e-2`. Thus the oracle is independent of either implementation: event `r`
belongs to principal ideal `a` exactly when `r <= a` and the parities match.
Union and intersection membership are respectively OR and AND of those two
membership predicates. All three implementations receive exactly the same
precomputed trace. This screen does not establish results for every width-two
presentation, native payload lifetime, concurrency, or transaction execution.

## Reproduce

From the repository root, using the exact Rust 1.100.0 toolchain:

```sh
python3 research/hardware-round4/supplemental/run.py prepare \
  --work research/hardware-round4/work/supplemental \
  --rustc /home/agent/.cargo/bin/rustc
```

`prepare` exports the fixed sources, appends wrappers, compiles an independent
binary with **Edition 2024, opt-level 3, codegen-units 1, LTO explicitly off,
panic abort**, and compiles/runs three focused correctness tests. It performs
no performance measurements. The separate `validate` entry point compares
every sampled trace operation with an independent oracle; final state is also
checked for #24/#27. Build commands, compiler verbose output, original and
generated source hashes, binary hash, test output and validation counts are
saved in `work/supplemental/build.json`. No Cargo dependencies are used.

Commit and publish the supplemental source, coordinate a time slot with the
other researchers, and replace `SOURCE_COMMIT_FULL_SHA` below by the full
40-character source checkpoint:

```sh
python3 research/hardware-round4/supplemental/run.py run \
  --work research/hardware-round4/work/supplemental \
  --checkpoint SOURCE_COMMIT_FULL_SHA \
  --output research/hardware-round4/results/supplemental-c3.jsonl \
  --repetitions 3 --cpu 0
```

The runner rejects changed wrapper files, a changed binary, mismatching pinned
source hashes, or a source checkpoint whose committed files differ from the
build, both before and after the matrix. It verifies single-logical-CPU
affinity before/after the run; child processes inherit the parent's requested
CPU (default 0). This is not physical resource exclusivity. It never overwrites
an existing evidence file. Generated modules and
their original prefixes stay under ignored `work/`; they can always be
regenerated from the committed manifest and fixed Git objects.

## Measurements and limits

The default matrix has 23 workload/representation combinations, three shuffled
timing repetitions (69 rows), then one separate allocation census per
combination (23 rows). Processes run strictly sequentially. #24 uses `q=256`
and `4096`, support 2 or `q`, and 2048 composite operations. #27 uses 4096
operations per scale. #29 retains 64, 4096 or 65536 events, one composite
operation per event.

Each timing row reports elapsed wall nanoseconds, exact operation count and a
validated ordered result digest. Throughput is `operations * 1e9 / elapsed_ns`.
**Per-operation latency sampling is disabled**; all latency fields remain null.
In particular, a periodic sample would condition #29 observations on chain
parity and could coincide with vector-growth boundaries. This supplemental
screen measures throughput and allocation census only, with no tail-latency
claim. Whole-loop timing includes checksum folding, `black_box` and each
operation's preparation.
Trace generation, initial representation construction and independent oracles
are outside the timed region; **no warmup pass is performed**. Vector growth
during history insertion remains inside it.

Allocation census passes use private thread-local counters and emit **null
timings**. Counts are successful allocator/reallocator calls, requested bytes
and deallocations during the operation trace. Requested bytes are not actual
copied bytes, live memory or DRAM traffic. Reallocations also contribute to the
combined allocator-call total. Construction and final destruction are outside
the operation region; temporary per-query allocation/free and history growth
are inside it. The timing binary has the same allocator wrapper, with counting
disabled. Retained vector capacity is a source-level payload capacity estimate;
it excludes allocator headers and is not RSS. #24's BTreeMap memory is not
invented from scalar counts, so its capacity field remains null.

CPU cycles, retired instructions, cache misses, branch misses, hardware atomic
operations, coherence events and actual moved bytes remain **null**. Physical
CPU/SMT/LLC/NUMA exclusivity has not been demonstrated. The formal hardware
performance gate remains **blocked**; all wall timings are classified
`exploratory_shared_host`. These results can expose implementation costs and
guide new math, but cannot establish an isolated-hardware speedup or compare
complete state engines.

## Falsifiable feedback questions

1. **#24 support is physical work only while support traversal is cheap.** Does
   sparse current-state support reduce enough dependent BTreeMap work to offset
   control costs? Does dense support reverse the result? A reversal motivates
   a mathematical density/representation transition criterion, with transition
   and arbitrary-update costs charged, rather than an unqualified sparse claim.
2. **#27 a small recovery witness can have a costly selector.** Does the fresh
   plan's allocation/selection cost exceed the arithmetic saved by reading a
   small witness? Can a sufficient statistic compile exact erasure-specific
   witnesses without a large table or losing the access restriction? This is
   a new representation/query tradeoff question; the dense control is not an
   optimal-decoder lower bound.
3. **#29 eliminating an index removes actual dependencies and state.** Do the
   two-word stable stamps reduce wall work and dynamic allocation relative to
   both original cut indexes on this family? If so, which part extends from
   this exact width-two theorem to richer dependency classes while retaining
   stable old-event semantics? Broader algebra is still required before any
   engine-level conclusion.
