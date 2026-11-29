# Independent local-publication and concurrency cost audit

Date: 2026-11-29, Asia/Shanghai. Read-only parent review; all new code is confined
to this fourth-round branch. This review does not upgrade inherited timing data
to formally isolated measurements.

## Frozen source ledger

| Source | Exact checkpoint | Inspected material |
|---|---|---|
| #2 concurrency | `176f2823da04b5c55d5f4d38bcc2077657a9303b` | Current Issue and all six comments; README; kernel-review; measurement-review; matrix-2 review; STATUS. Proof and measurement qualifications read independently; historical timing matrix not rerun. |
| #21 cross-track audit | `4662232a24f5dddaa9c056c5cea6d7eb23076feb` | Current Issue, empty comments, frozen.json, relevant CONNECTIONS sections: affine ranks, tree paths, residual publication and operator direction. This is the final C11 source, later than #25's creation parent. |
| #25 local residual publication | `35379f847c97405391c0cd38ada2b287a19476a8` | Current Issue, empty comments; LOCAL_SEAL; complete seal.rs; lib.rs parent/incident definitions; COLORED_PLANES; FIXED_GROUP_CELL; lifetime and dynamic-append arguments; prior-art review; report; final-audit manifest. |

Parent sources are accessible with `git show SHA:path`. Original branches and
Issues were not modified. #19 recovery was not taken over.

## Accepted mathematics and the physical work it still requires

The [local-seal proof](https://github.com/nazozero/nazo-state/blob/35379f847c97405391c0cd38ada2b287a19476a8/research/local-residual-publication/theory/LOCAL_SEAL.md)
is correct within its stated serial-writer, fixed-row, fresh-generation grammar.
The maximum local generation isolates the only potentially pending operation.
For its decoder, every changed visible row must contain the final sealed cell;
that coverage condition is both necessary and sufficient. Hidden-root single
replacement satisfies it. The complete local row still needs coherent collection.

| Theoretical property | Genuine eliminated work | Remaining or shifted cost |
|---|---|---|
| Seal embedded in last data word | No separate global phase word or remote descriptor/anchor address lookup | Final word still has atomic publication ordering and coherence effects |
| Completed residuals fold on next touch | No postcommit settlement traversal | Every touched old word is read, unpacked and folded before installing the next word |
| Degree at most three | Bounded incident footprint; arithmetic addresses available | Up to six SC loads per successful uniform attempt, summary arithmetic, validation branches and retry amplification |
| Root path with constant route state | No path Vec or preflight allocation | L shared SC stores and L update loads; serial arithmetic route; uninvolved internal queries can see physical changes |
| Fixed owner planes | Separate writers cannot overwrite the same atomic slot | Owner and slot discovery; dense K*N storage or paid sparse directory; different words can still share a physical line |
| One redundant group cell | Algebraic choice can reduce installed word support | Group membership/discovery, correction construction, mode selection, additional query cell and shared seal fanout |
| Native handle rather than XORing payload | Avoids moving/copying payload to perform the scalar code change | Stable storage, exact identity, acquisition and eventual reclamation remain explicit problems |

This is more than a renamed global descriptor: the pure local phase rule is a
specific representation theorem. It is not a demonstrated read/write speedup.
For the current fixed-u16 point-only interface a direct AtomicU64 array is a
stronger relevant control than comparing solely with locks. Both arrays can use
8N bytes; direct point replacement needs no coded path. Its relative simplicity
does not invalidate the coded group's different future capabilities.

The scalar format is base16/delta16/generation31/seal1, and the implementation
limits visible rows to 65,535. The counter never wraps. Increasing supported key
count or native handle width cannot silently preserve that packing budget. The
uniform reader's two-load leaf path is also not a mathematical lower bound:
the parent proof already permits a one-word leaf snapshot.

### Atomics are not free stores

Rust's [atomic module](https://doc.rust-lang.org/stable/core/sync/atomic/index.html)
states the C++20-based access model and the conditions around non-atomic or
overlapping-size accesses. The [LLVM atomics guide](https://llvm.org/docs/Atomics.html#atomics-and-codegen)
documents x86 SC-store lowering to XCHG. Source-level `rmw=0` therefore does not
mean no machine read-modify-write or synchronization cost. The inherited source
has only explicit SC loads/stores; code-generation observations and PMU event
counts must be labelled separately.

The parent #2 [kernel review](https://github.com/nazozero/nazo-state/blob/176f2823da04b5c55d5f4d38bcc2077657a9303b/research/concurrency/kernel-review.md)
already contains a portable Acquire/Release IRIW rejection for independent
writers and snapshots. That witness does not by itself disprove every possible
weaker-order single-writer seal design. It does prevent using native x86 stress
success as a proof that arbitrary SC-to-AR replacement is valid. Our kernels
retain SC throughout; no unproved weak-order speedup enters the accepted set.

### Logical independence is not a cache-line guarantee

The [Linux false-sharing guide](https://www.kernel.org/doc/html/latest/kernel-hacking/false-sharing.html)
explains how writes to one field can disrupt reads of another field in the same
coherence line, and documents perf-c2c as one analysis tool. Disjoint owner-plane
words are insufficient to infer independent physical traffic. Padding can reduce
sharing but increases memory, cache and TLB footprint. Our support theorem uses
declared placement, not unobserved ownership transfers.

## Preserved failures and incompatibilities

1. A visible-visible swap need not put the final seal in both changed query
   footprints. The parent three-vertex negative control still applies. Single
   replacement cannot be relabelled as an arbitrary atomic transaction.
2. The hidden balancing root is not a queryable native handle. Its phase may be
   outside the visible local footprint. Including it would change correctness,
   not merely benchmark cost.
3. One unvalidated collection may be torn. The local phase theorem is a theorem
   about a coherent row, not arbitrary individually atomic values.
4. Dynamic append changes complete decoder rows. The parent's four-to-five-vertex
   witness produces a stable but obsolete row that validates and returns the
   wrong value. Exact layout identity or a proved fixed-capacity interface costs
   reads/storage; current scalar benchmarks have fixed layouts.
5. Silent retained native borrows are invisible to writer-only scalar residuals.
   Their lifetime cannot be recovered from a wider writer counter alone. The
   parent's lease polynomial is a finite explicit communication construction,
   not a free or implemented concurrent reclaimer.
6. The group theorem optimizes one fixed kernel parameter and one fixed final
   cell. More groups, moving groups, multiwriter admission and arbitrary final
   cells change its optimization and publication premises.

None of these failures rejects the original route. They identify the state
information or representation invariants a generalization must supply.

## New contribution and compatibility assessment

[theory-seals.md](../theory-seals.md) proves an exact extension from scalar word
support to a weighted union of physical written lines, including the seal's
line. Its counterexample is realizable in #25's actual nine-vertex tree, not
only in arbitrary coefficient arrays. A fixed nonzero mode can minimize stores
yet be suboptimal for written-line support.

The construction retains the original logical update and publication grammar.
It changes which kernel representative is installed. It is therefore compatible
with #25's local phase proof without appending a separate descriptor protocol.
It also exposes a connection to #24's sufficient-information viewpoint: an
unnecessary full per-line history can be replaced by a homogeneous/mixed/forced
summary for this decision. This summary is only sufficient for the displayed
objective, not arbitrary future queries or ownership/lifetime.

The new optimizer has real preparation cost. Its first implementation uses a
preallocated vector, a line scan and sorting. It does not maintain an oversized
u16 histogram per group. A measured slowdown can lead to the fused-summary
construction, a different objective, or a representation with cheaper support
selection; it should not be dismissed as a parameter-tuning problem.

## Implemented experiments and interpretation

| Cases | Compared operation and controls | Measurements or checks |
|---|---|---|
| seal-read / direct-atomic-read / row-lock-read | Fixed indexed u16 point read, same initial rows and input stream | One worker or multiple read-only workers; source-load counts for explicit atomic code; elapsed time and sampled read latency |
| seal-replace / direct-atomic-replace / row-lock-replace | Fixed indexed u16 replacement; direct atomic is the strongest same-scope scalar control | One serial writer, exact final direct-array state; path-load/store work; no added native/key/TTL semantics |
| group-gauge-word / group-gauge-line / group-gauge-fused / group-lock | Atomic XOR update of six fixed leaf coordinates; 50% structured deltas and 50% independently generated deltas | q0 preparation and optimizer included; final direct-array equality; actual SC source stores; replayed exact line-support sum; allocation census separately |
| seal/direct/lock-one-writer-readers | One writer updates a leaf; readers query its logically unchanged parent | Detects physical path interference/retries without logical point conflict; original value asserted on every read; reader samples separate from writer metrics |

The group kernels expose arbitrary independent six-coordinate XOR updates in
their finite specification, not only equal deltas. The structured half is the
support counterexample regime. The group is always nonzero in the benchmark;
the finite checker skips the all-zero request. The group allocation deliberately
uses four 64-byte blocks to realize the physical-layout question. Its 256 bytes
per group must be charged; the lock control's observed allocation size is
reported separately. No free density advantage is claimed.

For multiworker cases, every worker has a fixed operation budget and separate
sample storage/PMU/census. A ready barrier precedes one published origin and a
start barrier. Throughput uses the last completion relative to that origin.
The first completion is recorded because concurrency decreases thereafter. The
run is neither a constant independent arrival-rate test nor a steady-state
fixed-writer-ratio experiment. `samples_ns` contains only reader samples; writer
sample count and quantiles have explicit writer names. PMU totals are emitted
only when every worker produces valid counters. No thread affinity or physical
resource isolation is inferred from this synchronization.

`source_atomic_*` counts only explicit atomic operations in these kernels; it
does not count lock-internal RMWs. `source_atomic_store_bytes` is eight times the
declared u64-store count, not cache or DRAM traffic. The metric
`replayed_written_64b_line_support_sum` is a deterministic trace reconstruction,
not a miss/transfer count. `source_kernel_hot_path_allocations=0` is a source
property; the separately executed allocator census is the observed quantity,
including any measured harness sample-vector growth.

## C1 verification completed in this environment

Rust 1.100.0 `(0ef1bc386 2026-11-09)` and Edition 2024 were used. The PATH initially
omitted `/home/agent/.cargo/bin`; the actual compiler was found and used instead
of substituting a different release.

- Eleven seal tests pass: six retained scalar tests, the realizable weighted
  counterexample, 84,240 finite optimizer instances, physical layout inspection,
  8190 sequential group requests with every split state checked, and a small
  semantic-control/multiworker smoke test.
- The smoke test compares all scalar/group controls and exercises three workers
  for read-only and one-writer cases. Its timing values are discarded. It checks
  sample separation and exact operation counts; it is not a performance claim.
- An independent all-set-partitions oracle adds 205,746 distinct mathematical
  cases; see the separate evidence receipt and theory document.
- Exact command: `cargo +1.100.0 test --manifest-path research/hardware-round4/harness/Cargo.toml --offline seals -- --nocapture`.

Formal hardware conclusions remain blocked by the root environment preflight:
physical exclusive resources/topology are not established, and PMU opening did
not provide the requested hardware events. Benchmark execution and the compact
receipts are managed by the root experiment runner, sequentially rather than
while this reviewer runs competing measurements. No cycles, misses, atomics or
coherence values are fabricated from elapsed nanoseconds.

## Source-access failures retained

The Intel Optimization Manual v50 PDF endpoint was found by official-source
search but the browsing reader rejected its 14,832,354-byte response. We use
LLVM/Rust/kernel primary documentation for the specific conclusions above,
not an asserted full read of that PDF. The version-specific Rust 1.100.0 atomic
documentation URL was inaccessible through that reader; the installed exact
compiler was verified and current official atomic documentation was read.
One attempted parent result filename `results/local-seal-check.json` did not
exist; this is not a missing-proof conclusion. The inherited final-audit and
Issue evidence links, rather than that guessed filename, identify the parent
acceptance receipts. No inherited acceptance count is described as rerun here.

## C2 response to measured selector overhead

The first exploration used frozen source `a599a63`. Its group-line result
motivated the next theory/prototype step, documented in Section 6 of
[theory-seals.md](../theory-seals.md). This step leaves both original policies
available and adds `group-gauge-fused` with the same fixed layout, objective
weights, request stream, SC memory order, finite generations and publication
method. No semantic gate or physical work requirement was relaxed.

The new proof reduces the physical-line cancellation calculation to six leaf
labels with weights [1,1,1,1,4,4] and a precise first-line bonus. A candidate
dominance lemma eliminates the need to scan/sort a generic line representation:
the last two nonzero labels contain an optimum, except for the explicitly
handled zero-tail mode case. An extra constant-size tie check preserves the
generic selector's smallest-label choice. This matters because equal weighted
cost can correspond to different actual word and line supports.

The first-line condition includes **d4=d5**, despite these two leaves themselves
residing elsewhere: their p=0 parent correction is in line 0. The final seal's
line remains forced. Zero is never selected as epsilon. An all-zero operation
is skipped by the publication history checker; the forced-nonzero-family
optimizer's answer is not described as the operation's global optimum.

Current C2 verification has twelve passing seals tests. The fused selector
agrees with the generic selector's exact epsilon on all 4096 two-bit requests,
plus full-width and tie controls. The split-state publication checker now runs
three policies, totaling 12,285 nonzero requests with every store checked.
These new finite checks establish neither a counterfactual timing win nor a
general algorithm for different layouts. The root runner will freeze and measure
the new source separately; no long benchmark was run by this reviewer.
