# Compiling the closed representation into a finite physical controller

2026-11-29, Asia/Shanghai. Follow-up to C1 source
`a599a63` and the exact #26 family at
`9ab062fb5cf074a67ec35a49772ce7c636f48e9d`.

**Status:** complete finite quotient, explicit static representation and a
reproducible compiler/checker. No Rust interpreter for these compiled tables was
run in C1 or C2. C3 adds a safe Rust compiled planner, with the independent
runtime checks and exact implementation budget in §9. This note does not convert
the small, non-isolated C1 timing differences into a speed claim.

## 1. What the experiment asks us to eliminate

The C1 line-envelope controller evaluates valid endpoints while scanning 79
family rows. Its extra selection work can overwhelm a reduction in the declared
write envelope. That scan is not part of the two-transfer theorem. The following
construction eliminates it without making the currently required global exact-key
lookup, rank calculation, native movement, or publication free.

This is a finite quotient of **all legal future local requests**, not a cache of
past executions. There are no memoization misses, eviction, mutable history or
per-instance selector bits. The local block must already have been selected and
its current representation must belong to the certified family. Global key
uniqueness and block selection retain their own costs.

## 2. Binary representation fibers

Let a normalized logical set record, in increasing residue order, whether each
residue has home 0, home 1, or both. The numbers of such logical sets of sizes
0,1,2,3,4 are respectively **1,2,5,12,29**. To see this, the lowest residue
contributes either one record in two ways or two records in one way, so
F(n)=2F(n-1)+F(n-2), with F(0)=1 and F(1)=2. There are 49 sets in total.

**Finite fiber lemma.** In the accepted 79-row family, 19 of these sets have
exactly one physical representative and 30 have exactly two. None has more than
two. This is a property of this particular complete certificate, verified by
partitioning all 79 rows by their exact normalized key sets. It is not a general
lower bound or assertion about all possible closed families.

Consequently, for a selected block and a changing request, the final logical set
has at most two candidate endpoints in the family. Filtering by the two-transfer
vacancy condition can only remove candidates; closure retains at least one.
The independent controller compiler obtains **536 normalized changing requests**,
of which **360 have one safe successor and 176 have two**, totaling **712 edges**.

The parent common-union rank lift is a bijection on the physical representatives
of a fixed actual logical key set. Therefore this at-most-two result holds for
every ordered residue universe, once the local block and requested logical change
are fixed. It does not bound the number of globally available insertion blocks.

## 3. Complete input alphabet

For a current normalized state s, let n be occupancy and r the number of distinct
residues. State membership and decoder-disjointness give a state ID in 0..78 from
the visible four-slot arrangement. Payloads are opaque and never inspected.

### Insertion and replacement

For a requested exact key `(q,h)`, classify q relative to the sorted distinct
current residues. The relation letter e is:

- e=2g for the gap before rank g, with g=0..r;
- e=2j+1 for equality with current rank j, with j=0..r-1.

Together with h in {0,1}, use letter `a=2e+h`, giving `4r+2` possibilities and
at most **18** across all states. This explicitly includes an existing residue's
other home, every interior gap, a new minimum and a new maximum.

If that exact key is present, the action replaces the value in its existing slot
and returns the original V. If absent and n=4, it rejects insertion and must
return the original incoming V unchanged. Otherwise n<=3 and the request changes
membership. Across the family there are

    sum over states with n<4 of (4r+2-n) = 267

such normalized insertions.

For finite compilation of a gap g, relabel each old symbolic rank >=g by one
greater rank and name the new symbolic residue g. This is a mathematical
relabeling, not a movement or rewrite of any stored record. At most four distinct
residues are involved because n<=3. Runtime classification uses comparisons;
it never computes `actual_key+1`, so u64 boundaries do not overflow. A gap which
does not exist in a particular discrete universe is merely an unused table row.

### Deletion

Once exact lookup resolves a local occupied slot, its physical slot number
0..3 identifies the deleted exact record and the native return source. There are
`sum_s n(s)=269` changing deletion requests. An absent key remains a no-op at the
lookup layer; the four-slot routing table also reserves explicit no-op words for
empty-slot inputs. No negative lookup is obtained for free from a known slot.

Thus a rectangular per-state route uses 22 entries: 18 insertion letters and
four deletion slots. Impossible relation letters have an invalid-input word.
The complete route has 1,738 entries: 536 changing, 269 replacements, 558
full-capacity rejections, 47 empty-slot controls and 328 unreachable letters.

## 4. Native execution words

Each selected action fits in 15 bits, stored in a u16:

| Field | Bits | Meaning |
|---|---:|---|
| Kind | 3 | Insert, delete, replace, full rejection, miss, invalid |
| Survivor move count | 2 | 0,1,2 |
| Request slot | 2 | New destination, deletion return source or replacement slot |
| First move | 4 | Two-bit source and two-bit destination |
| Second move | 4 | Two-bit source and two-bit destination |
| Reserved | 1 | Zero in an execution word |

For deletion, take and retain the exact requested V first. Execute at most two
source-to-vacancy transfers in the encoded order, each moving the actual owning
record without Clone. For insertion, place the caller's actual new key/value in
the encoded final vacancy. Replacement uses the existing exact slot. Full and
miss commands do not modify the representation. Full rejection must return the
incoming owner unchanged; the Python checker alone is not a proof of the Rust
API's return-ownership behavior. C3 retains the existing outer API and tests this
separately (§9).

The order is compiled from the acyclic movement graph, with the parent's
destination-order tie handling. The interpreter needs no fifth survivor cell.
Neither a full target-state copy nor a stored state ID is required. The state ID
is recomputed from the next visible arrangement when needed.

## 5. Geometry alphabet and optimal policy

The compiled objective here is specifically

    (number of equal-weight full-cell address-line envelopes,
     number of survivor transfers, lexicographic exact endpoint).

Fix line size L=64, cell stride s and cell alignment A. The only address parameter
needed by this objective is the first cell's address modulo L. Legal phases have
cardinality `G=L/gcd(L,A)`. For the checked 64-bit ABI layouts with A=8, G=8,
corresponding to offsets 0,8,...,56. The general formula, rather than an assumed
universal u64 alignment, governs other ABIs and larger alignments.

For each normalized request, store its one or two safe native execution words.
Duplicate the sole word when there is only one candidate. For each geometry phase
store the bit choosing the better candidate. Under A=8 the eight phase decisions
fit in one immutable byte per request. Actual s and A must be obtained from the
compiled type and bound to the selected table; the mathematical stride fixtures
32,40,88,280 are not substituted for runtime measurements.

**Cost-preserving factorization theorem.** The resulting controller chooses the
same endpoint as enumerating the whole safe successor set and minimizing the
stated objective, for every actual legal local request and every legal address
phase. It preserves exact native identity and the original closure guarantee.

**Proof.** The relation letter encodes precisely the common-union order type of
the current residues and the requested key, including equal residues and both
homes. Increasing relabeling preserves family membership, exact surviving source
slots, movement edges and vacancy order. The binary fiber lemma proves the stored
one/two candidates exhaust the safe endpoint set. Slot size and phase determine
each candidate's complete-cell line union independently of numeric residue names.
Increasing relabeling also preserves endpoint lexicographic order, with vacancy
fixed as the least symbol. Hence the precomputed phase bit selects exactly the
same minimizer. Executing its certified word realizes the exact request and ends
inside the same family; induction preserves future closure. QED.

This theorem does not cover NUMA prices, line-specific sharer counts, arbitrary
per-line weights, TLB phase, or measured stores. Those depend on more than `(s,A,
address mod64)`. The binary candidate factorization still exposes at most two
safe actions, but their additional dynamic cost evaluation must be charged.

## 6. Exact static-byte budgets and lookup bounds

The checker builds the following **table data**; these totals do not include
machine-code text, allocator metadata, native records or the global dictionary.

| Shared object | Representation | Bytes |
|---|---|---:|
| Visible pattern → state ID | 5^4 u8 entries; vacancy plus ranks 0..3; 255 invalid | 625 |
| Exact normalized state/home decode | 79 packed four-nibble rows; 8 means vacancy | 158 |
| State/request route | 79×22 u16 entries | 3,476 |
| Native action pairs | 536×2 u16 words, equivalently 536 u32 pairs | 2,144 |
| **Common tables** | Shared across all geometries using this family | **6,403** |
| Phase choices for one A=8 layout | One u8 per changing request | **536** |
| **One-layout total** | | **6,939** |

The route word either names changing request ID 0..535, or uses its high bit to
embed a nonchanging execution word. The remaining route-word space is unused.
With four different strides and the same A=8 phase contract, all common tables
are shared; the total is **8,547 bytes**. Arbitrary A uses
`6403+536*ceil(G/8)` bytes for one geometry.

A simpler flat policy stores 536×8 u16 selected words: 8,576 bytes of policy,
12,835 bytes including its smaller common tables. It is also fully checked.
The paired representation's phase byte and u32 action pair can be loaded
independently once the request ID is known, followed by a bit extract and word
select. It introduces an extra small data load but avoids most policy footprint;
actual instruction, dependency and cache costs need a new Rust experiment.

Per local operation, rank formation uses bounded comparisons on at most four
visible residues; request classification uses at most four residue comparisons;
then a bounded sequence of table loads, integer indexing and at most two native
transfers suffice. There is **no 79-row scan**, no allocation and no mutable table
update in this compiled model. These are constructive upper bounds, not a claim
that comparisons or metadata loads are free or instruction-optimal. The current
global exact lookup remains O(B) block visits, and row knowledge is transient.

The exact source also uses only 142 distinct command words. Pool compression
could reduce bytes further while adding another dependent lookup; it is not
required for the 6,939-byte construction and has not been implemented.

## 7. Finite evidence and trusted boundary

Run `python3 research/hardware-round4/scripts/check_controller_compilation.py`.
The checker:

1. Partitions the 79 rows into all 49 logical fibers and verifies multiplicity
   19×1+30×2.
2. Compiles all 536 changing requests, checking complete endpoint enumeration
   against a separate forward vacancy-move BFS and exact opaque object identity.
3. Builds every legal phase for each declared stride fixture, checks the selected
   word against all candidates, and proves flat and paired images equal by direct
   word comparison.
4. Reclassifies all 1,704 original concrete changing requests independently and
   compares the exact chosen native command for each of eight phases.
5. Tests 4,288 extreme-u64 lifted requests per fixture, including both homes and
   gap cases; numeric key identities remain separate from symbolic rank integers.
6. Checks all replacement/full/empty-slot control words and emits byte counts and
   hashes for the reconstructible static images in `results/controller-compilation.json`.

Stored opaque identities and execution order are checked. This is neither Lean
formalization nor execution of a future Rust table interpreter. A new Rust
implementation must independently verify native return ownership, its command
decoder and compile-time table/type/geometry binding before timing. The table
generator/checker is deterministic offline work and is not hidden in query cost.

## 8. The unresolved #28 exact-location problem

C1's finder/whole-plan contrast isolates a different cost: the maintained class
index locates a role witness while exact-key absence still scans the records.
Keeping q fixed does not make that full-key search independent of N. A static
local controller cannot repair it.

The concrete research question is now: construct a dynamic exact-key locator
whose state can evolve together with the class-homogeneous layout, preserving
bounded class count and exact negative queries, while charging locator bytes,
probe dependencies, full-key comparisons and every locator/cache-line write
caused by local record transfers. Fixed-class recourse and a cheap locator must
be proved compatible; simply adding key-specific eligible neighborhoods can make
q grow by the inherited profile lower bound. An explicit mature hash index is a
valid cost control, not an originality conclusion.

A minimal information boundary helps state the problem honestly. For N fixed
known distinct keys in N capacity-one blocks, all N! permutations are legal under
the one-class model. A locator that answers every position **without probing any
record arrangement** must distinguish all N! maps and therefore store at least
log2(N!) bits. The physical arrangement already contains that information; a
probing decoder may use it, so this does not imply the same auxiliary-space lower
bound for general locators. The target is a rigorous space/probe/repair tradeoff,
not an uncharged inverse map.

Finite quotients, static automata, table compilation and binary selection are
established tools. The specific contributions are the complete request alphabet,
the verified two-candidate factorization for this family, geometry-correct policy
lifting and an exact compact representation budget. Global novelty, concurrent
publication and a storage-engine performance breakthrough remain unestablished.

## 9. C3 native prototype, geometry control and independent evidence

`harness/src/layouts/orbit.rs` now implements `plan_compiled`; generated immutable
data are in `layouts/compiled_tables.rs`. `orbit-update-compiled` and
`orbit-inline-update-compiled` retain the original direct query decoder, whole
table exact lookup, `Plan` representation and native `apply` path used by their
enumerated line controls. Only the chosen safe successor is computed differently.
The 15-bit word reconstructs the transient original-source array consumed by
`apply`; it does not add a mutable state ID, cached history, owner pointer or home
bit to a block. Replacement, full rejection and missing deletion remain in the
original outer API, so the runtime reads only changing-request table entries.

The compiled path binds both `size_of<Option<Entry<V>>>()` and
`align_of<Option<Entry<V>>>()`. It uses the actual first-cell address modulo 64.
Supported pairs are strides 32,40,88,280 with alignment 8; every other valid V
falls back to the original generic line planner. `compiled_controller_fallbacks`
charges each such changing operation, and `compiled_geometry_bound` distinguishes
the path. The fallback preserves the original dictionary semantics instead of
rejecting a legal request because a static geometry table is unavailable.

For a controlled timing comparison, the benchmark table wraps every original
block in `repr(C, align(64)) Aligned<Block<...>>`. All variant blocks therefore
have first-cell phase zero; the complete container stride/padding is charged.
The original `Block` itself still has alignment 8 on this ABI and is separately
checked at every phase. The boxed container occupies 128 bytes per four-cell
block, while inline widths 16,64,256 occupy 192,384,1152 bytes respectively,
including 32 padding bytes per inline block. These are runtime-tested ABI values,
not universal Rust layout promises. The explicit-home control uses the same
alignment rule and occupies 192 bytes: its additional 64 bytes relative to the
boxed implicit block result from this particular padded benchmark layout, not
an information-theoretic necessity of storing four home bits.

This geometry control was required after discovering that C1's inline direct and
line runs had different allocator-selected first-cell phases. C3 is therefore a
new physical layout. Only the enumerated/compiled controls rebuilt within C3 may
be used as the timing comparison; differences from C1/C2 absolute times do not
isolate compilation. `cfg.n` requests records, rounded to a multiple of four;
the `records` and `blocks` metrics expose both denominators.

To keep the query path unchanged, the Rust implementation omits the proposed
158-byte packed-state decoder and retains the existing 625-byte query decoder.
Its generated controller arrays are therefore **6,245 shared bytes plus 536
bytes per geometry**. The active geometry and retained query decoder total
**7,406 bytes**; all four generated geometry arrays total **8,389 bytes**, or
**9,014 bytes** with that query decoder. The original 316-byte family is reported
separately as the control/fallback certificate. These count array data, not code
text, allocator metadata or cache misses. They intentionally differ from the
self-contained 6,939-byte construction in §6 because C3 preserves the existing
query decoder for causal comparison.

The Rust gate compares both planners at the **same actual address** for all
1,704 changing finite requests, eight address phases and four native value
layouts, under both ordinary and extreme-u64 order-preserving labelings:
**109,056 comparisons**. It checks the identical selected source array, survivor
count and line envelope, then executes the compiled result and validates exact
key identity and every payload byte. Separate non-Clone drop tests verify full
rejection returns the incoming owner, replacement returns the old owner, a miss
is a no-op, and 100 remove/reinsert rounds destroy each owner exactly once.
They exercise both a supported geometry and an unsupported geometry's counted
fallback. The geometry control also checks identical trace-level movement and
envelope counters between enumerated and compiled inline cases.

Reproduce the immutable image with:

```sh
python3 research/hardware-round4/scripts/check_controller_compilation.py \
  --emit-rust research/hardware-round4/harness/src/layouts/compiled_tables.rs
cargo +1.100.0 test --manifest-path research/hardware-round4/harness/Cargo.toml --lib layouts
```

The compiler receipt binds the generator, family and emitted Rust array hashes.
The native test scope is distinct from the Python finite certificate; neither
establishes performance or hardware resource isolation. C3 timing and hardware
admission are recorded by the common experiment coordinator.

### Coordination and originality boundary

The independently frozen fourth-round [Issue #34 C5 hardware note](https://github.com/nazozero/nazo-state/blob/374bf7acaf5e5fa81a69294442eda2a94e32c712/research/cache-line-orbits/theory/ORBIT_HARDWARE.md)
already gives a 79×20-u16 minimum-survivor plan table and a compiled decoder.
No files were copied from or modified on that branch. Finite compilation itself
is overlapping work and is not claimed as a new result here. This branch's
additional, narrowly stated results are the verified at-most-two fiber bound,
complete paired action factorization for this family, physical-phase-dependent
line/move/lex policy and the controlled experiment that retains the old global
lookup/query decoder. The inherited two-move family remains #26's result.
