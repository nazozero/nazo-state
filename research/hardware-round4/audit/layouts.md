# Layout and physical-representation audit

Date: 2026-11-29. Independent fourth-round read of fixed checkpoints; no original
research branch was edited. Derived code is confined to this research branch.

## Fixed source inventory

| Issue | Reviewed immutable checkpoint | Material |
|---|---|---|
| #3 | `5fc11dd75f7d51daad150d85bee7c238cb87e671` | Issue record, layout findings, limited dependent/independent read results and K4 provenance |
| #16 | `01e9e2854fe21bc0289307db580907ab8b51921b` | Latest RESUME, RANK_THEOREM_STATUS; diff from older CP13 `672f3ce...` includes the complete analytic rank obstruction and independent checks |
| #17 | `1a39d0574fcad0a918adee4995b790296e4b6292` | Issue, lifecycle/transaction scope and hardware evidence boundaries |
| #26 | `9ab062fb5cf074a67ec35a49772ce7c636f48e9d` | Full Issue, report, rank theorem, core/table source, independent finite checker and certificate description |
| #28 | `16a49082ccec43d00c354bae1e640487ecfb5a52` | Full Issue/report, identity proof, weighted controls, Rust core and weighted verifier |

Sources are reproducible with `git show SHA:PATH`. Issue summaries alone were not
used to infer hot-path cost. The first #16 Issue body still pointed to a partial
checkpoint; the final audit incorporates the newer complete rank theorem. The
universe-size/rank-equivariance qualifications remain essential.

## What is proved versus what performs hardware work

| Construct | Genuine reduced work opportunity | Remaining hardware bill / scope |
|---|---|---|
| #26 implicit home bit | Avoids per-record mutable home storage; exact two-transfer local closure | Only one model identity bit is omitted, not an arbitrary cached hash; Option tags, alignment and payload layouts remain |
| #26 four-slot decoder | Fixed shared 316-byte family, no per-query heap allocation | Up to four-residue ranking plus a linear 79-row search on each decoded block; lookup is O(B), and plan/apply decode again |
| #26 direct decoder control | Replaces row search with one 625-byte immutable lookup after identical ranking | Same representation, same O(B) global scan, same full-key model; ordinary implementation improvement |
| #26 dense ordered composition | O(log B) exact lookup in proof | Dense-order invariant forces Omega(B) block crossings for inserting a new minimum; no theorem gives its query bound together with unordered two-global-move bound |
| #28 marked exact lift | Stable classes yield bounded support and exact identity transport; weighted source-set optimization is proved | Fixed q, fixed template, no surviving reclassification in the weighted subset proof; address destinations may change |
| #28 maintained witness buckets | With q fixed, candidate discovery avoids N-block scans | 2^(q+1) heads; O(N) links; each relink may write unrelated neighbor/head cache lines; full-key absence still scans boxed cells |
| #28 stable owning boxes | Native payload address survives handle moves | Allocation, pointer dereferences, extra headers, key/value heap bytes, and lifetime costs remain; moving an 8-byte handle is not moving all reachable payload bytes |

The #28 source `path()` allocates `seen`, `parents`, `VecDeque`, a `steps` vector
and potentially grows `steps`. `touched()` adds a further vector in mutating
operations. These are implementation costs, not a mathematical need for allocation
per request. They remain in the frozen control so the harness can expose them.
The shared index is part of the full physical write footprint; `changed_blocks`
counts alone do not measure isolation or cache ownership transfers.

The exact class-profile lower bound in #28 says different key-dependent permitted
block sets need different classes in its homogeneous reduction. Thus q can grow
with N for ordinary key-specific neighborhoods. Keeping q=3 in a prototype is a
declared restricted model, not a reduction of arbitrary dictionary placement to
three classes. The prototype legitimately rejects layouts outside its admission
contract; those rejections cannot be treated as successes in an engine comparison.

## Executable kernels and semantic boundaries

The harness uses Rust 1.100.0 / Edition 2024, standard library only. All layout
code forbids unsafe. Derived source provenance is recorded in each module.

| Cases | Timed operation and controls |
|---|---|
| `orbit-read-scan`, `orbit-read-direct`, `orbit-read-explicit` | Exact `(u64 residue, home bit)` full-table lookup, 7/8 uniform hits and 1/8 exact misses; same initial physical records; returned `&Native` reads identity and two payload bytes |
| `orbit-update-scan`, `orbit-update-direct`, `orbit-update-explicit` | Full-capacity remove+reinsert pair, preserving exact old native value; all global lookup, planner and mutation work included; explicit control pays one byte of home bitplane per block |
| `orbit-update-line` | Same pair/closed family/direct decoder; selects safe successor by full-cell line envelope before movement count; candidate-evaluation cost is inside timing |
| `orbit-update-compiled` | Same direct decoder, exact lookup and native apply as line control; immutable binary candidate table selects the identical line/move/lex optimum at the actual bound geometry |
| `orbit-inline-update-direct`, `orbit-inline-update-line` | Same exact pair trace with native inline `[u8; 16/64/256]` payloads and no Clone/Copy; paired minimum-transfer versus line-envelope controllers; no owning pointer substituted for inline data |
| `orbit-inline-update-compiled` | Same inline widths, pair trace and original query/apply as inline-line; only safe-successor selection is compiled; all static arrays and padded containers charged |
| `marked-finder`, `marked-plan` | Same frozen admissible request; first includes only class finder, second additionally exact full-key uniqueness scan; no mutation/publication in either |
| `marked-cycle` | Grow+insert, named removal, capacity shrink at a fixed target/class; retained as a settled-workload negative control because the observed trace stops forcing repairs |
| `marked-churn` | Seeded varying target, charged current singleton-kind read, same-kind grow+insert/named remove/shrink; exactly two old-record transfers on every cycle; complete lookup/planning/index relinks included |

The finder/whole-plan timing difference is a component decomposition, not a
semantics-equivalent engine race. The update pair is two dictionary operations;
the marked cycle is three sequential operations and is not an atomic transaction.
The result fields identify these denominators. Layout cases require one thread;
they cannot silently claim concurrent semantics through a single-thread trace.

The original boxed cases implement neither Clone nor Copy and own a variable-length
byte buffer. Only their owning Rust representation moves; the pointed-to payload
remains at its original address. In those cases `payload_bytes` changes separately
allocated bytes and does not make inline record movement proportional to payload
length. The separately named inline cases have no payload pointer: their complete
native arrays move with the record. Only widths 16, 64 and 256 are supported, and
unsupported widths are rejected. Actual Rust cell stride and entry size, first-cell
address modulo 64 and inline payload width are emitted; a model's 40-byte fixture
is never substituted for the measured type layout. Full payload bytes are validated
after timing and the table is exposed to `black_box` around the timed interval.
A borrowed read touches first/last payload bytes, not every byte. Exact drop and
stable-pointer checks are separate from timing, avoiding an atomic drop counter
in benchmark hot paths.

Orbit keys intentionally retain the inherited 65-bit model; `key_bytes` and
`read_pct` do not change that contract. Marked cases use variable-length exact
keys (at least eight bytes) with a common prefix and a unique eight-byte suffix,
so equality cost remains visible. They reuse a preallocated incoming native
record; algorithm scratch allocations remain timed. Setup uses a deterministic
distinct-key bulk loader to avoid O(N^2) test initialization. Timed insertion still
executes its original uniqueness check. All resulting exact records are audited
after timing in a linear pass.

## Count and measurement interpretation

Software `semantic_survivor_representation_bytes` multiplies completed native
source-to-destination transfers by Rust `size_of<Entry<Native>>()`; it does not
claim that the compiler issued that number of stores or that DRAM moved that
many bytes. `heap_payload_bytes_moved=0` follows from retaining each owning box,
not from a claim that payload accesses are free. The marked variant reports
handle transfer charges using the actual pointer type size. Inline cases separately
report their semantic array bytes transferred; these remain source-level movement
charges and are not falsely called measured memory-bus traffic.

`software_full_cell_write_line_envelopes` is the complete-cell address envelope
defined in `theory-layouts.md`. It is neither a PMU event nor a precise source
discriminant-write trace. Actual cache traffic needs supported events with an
identified PMU model and data-source/coherence interpretation. Source counters
are intentionally distinguished from cycles/instructions/branch misses.

Per-case footprint fields cover active table representation, shared immutable
decoder tables, requested heap key/payload bytes and #28 layout/index buffers.
They exclude allocator internal overhead and do not replace RSS/PSS measurement.
Rust default-layout sizes are read from the actual compiled program; one bit
saved mathematically need not save a byte or cache line physically.

## Hardware-to-mathematics feedback already implemented

The complete 79-state relation has 2,364 legal safe successor edges for 1,704
state/request pairs. The original minimum-transfer policy discards alternatives
that can touch fewer address lines. A 40-byte-stride example has one survivor
move touching three line envelopes and a valid two-move successor touching two.
That geometry is a declared mathematical fixture; runtime cell sizes and base
offsets are recorded independently, including niche optimizations for boxed values.
Both retain exact semantics. `orbit-update-line` makes this distinction executable;
its finite Rust checker covers all 1,704 changing requests with native tokens.

Theorems A/B in `theory-layouts.md` show why reselecting within the closed relation
and lifting by common residue ranks preserve correctness. They do not prove a
hardware speedup. A negative timing result can distinguish cost-model omissions,
planner overhead and representation limitations rather than prematurely rejecting
the underlying mathematical family. The fixed direct decoder is the paired
control needed to separate the first two causes.

## Primary external references

- Rust `size_of`: <https://doc.rust-lang.org/std/mem/fn.size_of.html>. Array stride
  includes alignment padding, and non-primitive default layout is not a universal
  stable byte contract. The runtime toolchain is fixed; live docs were 1.100.1.
- Rust `Box` memory layout:
  <https://doc.rust-lang.org/std/boxed/index.html#memory-layout>. Sized Box is an
  owning pointer; pointed allocation and its ownership must remain accounted.
- Linux kernel false-sharing documentation:
  <https://kernel.org/doc/html/latest/kernel-hacking/false-sharing.html>. Shared
  cache-line accesses with writes can couple unrelated fields; perf-c2c is a
  diagnostic when the hardware/platform supports it. Padding trades footprint
  against contention and is not automatically a win.
- Original first-three-round proofs and source paths are fixed above. Classical
  Graver decomposition, Hall/matching paths, metric shortcutting and table lookup
  are prior mechanisms, not inventions claimed by these kernels.

No supported physical exclusivity or PMU availability is inferred from successful
Rust execution. Hardware qualification and official/exploratory run classification
are controlled by the common fourth-round protocol and receipts.

## C1 feedback: a settled trace was not sustained repair

The original fixed-target `marked-cycle` permits one initial repair to change the
anchor's class. Later insertions can fit the anchor directly, so its average
survivor movement tends to zero. Its source and measurements remain preserved;
they do not represent sustained layout conversion.

`marked-churn` is a new, explicitly adaptive workload. The seeded trace chooses a
target index, reads its full capacity-one singleton class through a charged
metadata accessor, and chooses that same class for the off-map incoming record.
The full anchor cannot take a duplicate role, while a resident of the other class
exists, so insertion must transfer one old record into the grown anchor. Named
removal leaves a vacancy at the donor; shrinking the two-record anchor must move
one old record back out. Each cycle therefore has exactly two survivor handle
transfers. The incoming key/native payload never changes and its class is set
only while it is outside the logical map. Resident keys, payloads and classes are
preserved. Target selection, metadata access, key lookup, planning and relinking
are all timed. Per-cycle minimum/maximum and the number of cycles with movement
are reported and checked; finite controls cover N=2,3,16,256.

This fixes an experiment-admission error, not an algorithm speedup. The old cycle
and new churn have different traces and must not be described as a paired
performance win. Finder/whole-plan controls retain their own identical immutable
request and are not silently retargeted to this adaptive workload.

## C3 feedback: compile the safe relation and control physical phase

`theory-controller.md` proves and finitely checks that the accepted family has
only one or two representations of each normalized logical set. Its 536
normalized changing requests have 712 safe successor edges. The compiled line
controller stores pairs of safe native actions plus an eight-phase selection
mask. It eliminates the 79-row planner traversal while preserving the original
exact lookup, direct query decoder and native apply path. This is not a global
lookup improvement. The paired C3 cases compare `orbit-update-line` against
`orbit-update-compiled`, and their inline equivalents.

Actual cell stride/alignment must match a generated phase table. Unknown valid
V geometries use the original generic planner and increment
`compiled_controller_fallbacks`; this restriction does not reject a legal
dictionary request. The timing cases' supported native widths bind without
fallback. Array costs are 6,245 common + 536 per geometry; 8,389 for all four
generated geometries, with the retained 625-byte query decoder and original
316-byte family reported separately. No new per-block mutable metadata is added.

C1 inline variants happened to have different malloc-selected phases (direct
48, line 16), preventing a clean policy-only attribution. C3 fixes every table
block's first-cell phase to zero through a safe 64-byte-aligned wrapper. Its
actual block stride and padding are charged using
`table_block_stride_bytes`, `table_alignment_padding_bytes`, and
`inline_table_bytes`; `benchmark_block_alignment_bytes` and
`first_cell_address_mod_64` state the contract. All orbit controls share this
rule. The explicit-home control's 192-byte padded container versus a 128-byte
boxed implicit container is a benchmark layout choice, not a lower bound for
explicit home storage. C3 timing must be compared within the same rebuilt
binary, without attributing changes from C1/C2 to the controller alone.

`n` denotes requested records, not blocks: the actual capacity is
`4*ceil(n/4)`, with at least one block. `records` and `blocks` report the two
quantities directly. The correctness fixture keeps the original Block separate
from the benchmark wrapper and checks all eight actual address phases. Four
native layouts × eight phases × 1,704 changing requests × two residue liftings
give 109,056 identical enumerated/compiled native plans and validated transitions.
Additional Drop tests cover supported and fallback layouts, full rejection,
replacement, missing deletion and repeated exact owner transfers.

Independent Issue #34 C5 at `374bf7acaf5e5fa81a69294442eda2a94e32c712`
already compiled minimum-survivor plans. Compilation is acknowledged overlap,
not claimed invention. Our additional result is the exact binary-fiber bound and
physical-phase line objective, with unchanged lookup controls. Neither result
establishes a storage-engine speedup or worldwide novelty.
