# Adversarial review of finite residual publication

Issue [#25](https://github.com/nazozero/nazo-state/issues/25), 2026-11-29.
Fixed research parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Reviewed construction checkpoint: `44e25bcb3f812abaf089777453fa221fd8bc2cd0`.
Review type: independent mathematical/source inspection, not a proof-kernel
certificate, an independently repeated performance benchmark, or a priority claim.

**Finding:** the counter-based and final-edge-anchor constructions have a
coherent SC correctness argument under their stated finite, single-writer
contract. No core implementation defect was found in this inspection. The
boundary-witness and anchor changes are substantive research progress beyond
placing a conventional descriptor around the inherited tree. Their contribution
must remain attached to the exact representation, invariants and charged costs.
Neither construction is yet a general transaction or native-lifecycle engine.

## 1. Evidence inspected and assumptions retained

The source inspection covered `prototype/src/lib.rs` and
`prototype/src/anchor.rs`, including constructors, route generation, every
writer/read transition, guard destruction and the tests present in those files.
The accompanying mathematical inspection covered `theory/THEORY.md` and
`theory/ANCHOR.md`. The source hashes at the reviewed checkpoint are:

| File | SHA-256 |
|---|---|
| `prototype/src/lib.rs` | `a5a6df61ccc1df5662dca715b397cf63ebea714eca414a1a10c09dd0789a9646` |
| `prototype/src/anchor.rs` | `53a734a4e30e49897ca483888983dea755e7fef1a41af6d48dcbc8d255aea90d` |
| `prototype/Cargo.toml` | `6b3ceee45b94ec826c5ebefc319fb2ac1b4474f076cb0387de23828cb442682c` |
| `theory/THEORY.md` | `2e23a75c6bf2e6bb34ec4097f4f546b552a3774e97d9c390abed61d2ed231a56` |
| `theory/ANCHOR.md` | `844b84385fa6e0bd94bc6da1ae2c82f0fd1fcd906edea70c5265c1bdee6311cb` |

The workspace may advance after this review. A later extension or source edit
does not inherit approval merely by retaining the same file name. The independent
checker and compiler receipts are separate evidence; this review does not count
their executions as tests performed by the reviewer.

The proof uses all of these premises:

1. Fixed arithmetic tree, fixed scalar decoding rows and valid vertex IDs. Each
   shared edge is one actual 64-bit atomic word. All shared accesses are SC.
2. Exactly one writer capability for the reviewed implementation. A new nonzero
   generation begins only after the preceding repair finishes, including its
   selected settlement. This is global writer order, not merely an observation
   that previously touched edges look committed.
3. Generations never wrap. Exhaustion rejects a nonzero operation before its
   first shared mutation. No-op swaps install no zero-delta pending word.
4. Existing deltas are absorbed only after their operation committed. A cleanup
   changes nonzero delta to zero at most once for that generation on that edge,
   preserving its generation. No abort uses the same zero state before commit.
5. Readers validate the complete packed incident words. An accepted first
   collection and validation therefore delimit a common interval without an
   intervening overwrite of any observed word.

The bounded experiment does allow arbitrary reader pauses across any number of
repairs admitted before exhaustion. It does not turn 16- or 32-bit generations
into an indefinitely reusable timestamp domain.

## 2. Source and proof audit

### 2.1 Counter-based maximum-generation decoding

Observing generation `G` proves that all smaller generations have committed:
the sole writer could not have installed `G` otherwise. Thus the interpretation
of a coherent incident vector has at most one unknown Boolean phase, even when
several historical generations remain physically present. For

```
Q   = affine XOR XOR_e (base_e XOR delta_e)
G   = max_e generation_e
rho = XOR_{e : generation_e = G} delta_e
```

the answer is `Q XOR ([C<G] * rho)`. The implementation retains `G` when `rho`
cancels. Discarding such a generation would discard evidence about older
generations; the current `Summary::combine` does not make that mistake.

The settled flag is also attached to the retained maximum, rather than ORed
across unrelated older generations. A delta-zero word at that maximum proves
commit only under the no-abort and commit-before-cleanup premises above. This
interaction was explicitly reported during review and is now qualified in the
theory. The abort extension must disable the shortcut or distinguish the two
zero states.

The `AllGroups` control is conservative but correct: if all grouped coefficients
vanish, `Q` is phase independent; otherwise it evaluates every collected word
against the one sampled committed prefix. Its extra phase demand is a cost
comparison, not a correctness failure.

### 2.2 Validation, writer state and guard behavior

Every nonzero installation uses a strictly newer generation on each touched
edge. The only same-generation modification is its single nonzero-to-zero
settlement. Hence equal full words in the two collections exclude an intervening
store. The optional phase/anchor load occurs after the last first-collection
load and before the first validation load. It is therefore inside the common
frozen incident interval and supplies a legal linearization instant.

If phase dependence cancels or a local committed witness suffices, the answer
is correct throughout that interval. A new unrelated repair or a changing
global prefix does not require retry if the actual incident words remain
unchanged and the decoded answer is independent of it. An empty row, permitted
by the one-vertex constructor, returns its affine constant and can linearize
anywhere in the read interval; the common-interval formula with maxima/minima
over observed edges should be stated only for nonempty rows. That small proof
boundary was reported to the theory author.

Both route variants enumerate a simple tree path. Choosing the larger current
vertex cannot climb a common ancestor past the other frontier: ancestors have
smaller IDs. A path has exactly one incident path edge at each logical endpoint;
the counter prototype's two-entry boundary array therefore cannot overflow on
a valid nonzero swap. The anchor preflight identifies those same endpoint
edges before any shared mutation.

The non-cloneable writer and its `pending` flag enforce the serialization
assumption through the safe public API. A normally dropped `Repair` completes
without new allocation. Forgetting a live repair preserves `pending=true`, so a
later `begin` returns `UnfinishedRepair` instead of reusing an unfinished
generation. This preserves safety but can permanently stop that writer's future
updates. It is not abandoned-operation helping or crash recovery. A dropped
repair commits rather than aborts; final engine panic semantics remain a
separate obligation.

### 2.3 Boundary settlement

After publishing a uniform path increment, cleaning its one or two endpoint
edges makes every affected query phase independent or locally certified:
unsettled internal pairs cancel; any row whose coefficient was changed by
cleanup sees that same cleaned edge as a commit witness. Off-path rows retain
their earlier certificates. The inductive quiescent guarantee therefore survives
arbitrary admitted histories, not only an isolated swap.

The two/four bound during ordered/two-ended installation concerns the boundary
of a **coherent** partial physical state. A mixed first collection can still
produce a spurious coefficient, perform a publication load and later fail
validation. Such attempted loads and retries must be counted. The theory now
states this distinction; it is material to any future contention claim.

### 2.4 Final-edge anchoring

For a fresh generation `g`, every preceding path installation records the same
anchor edge `a`. Before the final store, `generation(W_a)<g`; the final anchor
store both installs that edge's increment and changes this predicate to true
for every already installed `g` term. All later generations on `a` preserve the
predicate `generation(W_a)>=g`. Changing its own stored anchor ID is harmless:
old readers inspect its generation directly, without following another pointer.

The anchor prototype consequently removes the separate publication word and
publication store. A nonlocal anchor needs only one load inside the frozen
incident interval; it need not remain unchanged afterwards. A locally observed
anchor is already covered by ordinary validation and can certify either the
old or committed phase. Settlement of the opposite endpoint's edge is enough
to restore entirely incident-only quiescent reads. These arguments match the
inspected source transitions.

This remains a single unresolved local phase argument. It does not justify
sampling an arbitrary vector of independent phases once.

## 3. Charged state and the limits of the current measurements

For a nonzero path of `L` edges, the construction-level comparison is:

| Variant | Installed edge stores | Further edge stores | Separate publication stores | Additional phase loads in a successful point attempt |
|---|---:|---:|---:|---:|
| Counter, lazy | `L` | `0` | `1` | `0` or `1` |
| Counter, boundary | `L` | `min(L,2)` | `1` | `0` or `1`; `0` after every completed boundary repair |
| Final-edge anchor | `L` including commit | `[L>1]` | `0` | `0` or `1`; `0` after every completed settlement |

The all-vertex quiescent guarantee starts from a clean initial state and assumes
every preceding repair uses that variant's settlement. Mixing an earlier lazy
repair into the counter history can leave off-path rows uncertified; one later
boundary repair does not repair arbitrary untouched history.

All three still require `2 degree(v)` incident-word loads per successful
point-read attempt. Operand reads, old-word loads before every store, route
construction, failed attempts, and counters in the harness are additional work.
The anchor preflight is an extra `O(L)` traversal in the present implementation.

`shared_scalar_bytes()` measures **atomic payload**, not total allocated memory:
`8|E|+4` bytes for the counter variant and `8|E|` for the anchor. A complete memory
receipt must additionally identify:

- The `Shared` layout, boxed-slice pointer/length, allocation alignment and
  allocator overhead; `Arc` strong/weak counters and its allocation header.
- Each `Writer`, `Reader`, live `Repair`, read attempt, copied incident array,
  summary, frontier, boundary IDs and cost counters.
- Ordered-route vector lengths and capacities. Two-ended
  `path_capacity_words=0` means no dynamically allocated route, not zero local
  storage. The `Route` enum still has the layout required by its largest variant.
- Immutable native values and any key/owner directory added by an extension.

`Reader::clone`, construction and destruction may manipulate `Arc` counts;
zero query RMW does not make setup and teardown RMW-free. Retained history is
one latest tuple per physical edge, already included in the array; there is no
allocated descriptor per historical generation in these two implementations.

The anchor packing spends 16 bits on an edge address and reduces the generation
horizon from 32 to 16 bits at the same atomic width. This trade is part of the
result, not an incidental implementation detail. Counter exhaustion is a valid
finite construction boundary and a remaining extension problem.

The immutable-arena test establishes a useful limited fact: swapping scalar
handles need not copy or relocate the associated native `String` and boxed
payload, and an existing immutable borrow can remain valid while that arena
is retained. It does not implement deletion, reclamation, mutable native values,
or an indefinitely growing arena.

## 4. Narrow multiwriter extension: qualified proof and a concrete pitfall

This section reviews a proposed extension communicated during the study. It is
not implemented by the inspected single-writer modules.

Give each edge an immutable owner color. Give each writer a fixed logical
operand/write domain, with these domains pairwise disjoint. Each writer performs
serial repairs using only its own edges and, for the anchor variant, its own
anchor. Physical routes of different writers are therefore disjoint, although
their internal vertices may overlap or lie inside another writer's logical
domain. Owner metadata and lookup are charged. Generations are compared within
one owner color only; independent counters have no cross-color dominance.

### A necessary writer-side correction

The single-writer helper `committed_label = XOR(base XOR delta)` cannot be
reused for multiwriter operand reads. Another writer may have partially
installed a path through that vertex, leaving a nonzero physical projection
despite having zero completed logical effect there.

Concrete four-vertex star, initial labels `[1,2,4,8]`:

1. Writer A swaps leaves 1 and 2 with increment `2 XOR 4 = 6`, but installs
   only the edge to leaf 1 before pausing.
2. Writer B intends to swap root 0 and leaf 3. Its true operands remain `1,8`.
   The provisional fully evaluated root projection is `1 XOR 6 = 7`.
3. Using the single-writer helper would choose increment `7 XOR 8 = 15`
   instead of `1 XOR 8 = 9`. Publishing B would produce root label 14.

The logical domains and the physical paths are disjoint in this example.
The repair is to read operands through the validated per-color decoder. Since
no other writer changes those logical operands, and this writer has not yet
started its repair, separately validated operand reads are stable and form the
correct preparation state. This adds real read/validation cost.

### Why a single label can need only one phase sample per color

Accept a full double collection and let `I` be its frozen incident interval.
For each owner color, retain its local maximum and residual separately. All
older generations of that color are already committed.

Consider a color that does not logically modify queried vertex `v`. Every one
of its complete increments has zero residual at `v`. If its collected maximal
coefficient is nonzero before commit, at least one further incident installation
is required before that operation can commit: otherwise its complete residual
would remain nonzero. Such an installation cannot occur inside `I`. Hence that
phase cannot change from zero to one during `I`. If the coefficient is a
postcommit cleanup remnant, its phase is already one throughout `I`. A local
committed witness gives the same constant conclusion.

At most one writer's logical domain contains `v`. Thus all non-owner phase
contributions are constant throughout `I`; at most the one logical owner's
relevant phase can vary. Sequentially sample each surviving color phase inside
`I`. If the owner phase is sampled, choose that instant as the read's
linearization point. Every other sampled contribution has the same value
there. If no varying owner phase is needed, choose any instant in `I`.

This proves the proposed single-label rule under the explicit premises. It
does not handle dynamic ownership, conflicting routes, overlapping logical
operand domains or independently advancing generations in one shared word.
No CAS is required to resolve physical conflicts because this model excludes
them through fixed ownership; that is a restriction, not a general CAS
elimination theorem.

### A multi-label query breaks that argument

Use the arithmetic tree with eight vertices and labels `[0,1,2,3,4,5,6,7]`.
Writer A swaps `(4,0)` using edges `3,0`, anchor 0 and increment 4. Writer B
swaps `(6,3)` using edges `5,1,2`, anchor 2 and increment 5. The physical paths
are disjoint and the logical domains `{4,0}` and `{6,3}` are disjoint.

Query the vector of labels at vertices `(4,6)`, whose incident footprint is
edges `3,5`. Install both non-anchor paths and collect that footprint. Read A's
anchor before either commit, obtaining the old value 4. Commit A, then B,
pausing both before settlement. Read B's anchor, obtaining its new value 3.
Recollect edges `3,5`: both are unchanged, so ordinary footprint validation
accepts `(4,3)`.

The legal projected history is only

```
(4,6) -> (0,6) -> (0,3).
```

The returned vector never existed. Multiple varying logical owners require a
phase snapshot or some stronger validation/construction. Single-label
linearizability is not a multi-label snapshot theorem.

## 5. Prepared batches and optimal settlement within the decoder grammar

For a fixed binary linear decoder `x = affine + A c`, let `q` be a prepared
finite cell increment, `H=supp(q)` and `R=supp(Aq)`. Assume nonzero `q_e` for
every installed cell in `H`. Select anchor `a` in `H`, install all other cells
first with shared generation/anchor, and install `a` last. The same monotone
anchor proof publishes the complete increment `Aq` atomically.

Write `N(S)` for the set of query rows observing at least one cell in `S`.
Choose postcommit cleanup cells `K` in `H` excluding `a`. Within this exact
decoder, every affected row avoids an extra phase load precisely when

```
R subseteq N({a}) union N(K).
```

A row observing the anchor knows commitment locally. A row observing cleanup
has a zero-delta maximum witness. A remaining row keeps its original complete
coefficient; it needs no phase precisely when that coefficient is zero.
Conversely, an uncovered nonzero row has none of these certificates.

If `R` is nonempty and its minimum cover by cells of `H` has size `tau`, choosing
the anchor from such an optimal cover leaves exactly `tau-1` cleanups. For a
fixed anchor, instead minimize a cover of `R \ N({a})`; it need not attain
`tau-1`. If `R` is empty, cleanup cost is zero, never negative. If `H` is empty,
the update is a no-op and needs no anchor. Cover selection, storing `q`, and
discovering its support remain charged work.

This is a necessary/sufficient condition for the specified decoder's extra
load to disappear. It is not a lower bound for all encodings or synchronization
protocols. It gives a useful parameterized construction even where finding a
good cover is expensive.

The subsequently inspected `theory/BATCH.md` specializes this cover to tree
incidence and proves `tau = |R| - nu(H[R])`, where `H[R]` contains only allowed
edges with both endpoints residual. Its upper bound handles isolated vertices
of `H[R]` correctly by choosing incident edges from all of `H`, possibly ending
outside `R`. Its lower bound reduces a cover to private-endpoint stars; only
all-residual stars save one edge, and one edge from each such star forms a
matching. No defect was found in this elementary partial-cover proof. Applying
the usual full-graph edge-cover formula directly to possibly isolated `H[R]`
would not suffice. The tree's injective incidence map also ensures `R` is
nonempty for nonzero `q`; the empty-residual case above is for more general
linear decoders.

## 6. Prior-art positioning after these refinements

The detailed primary-source comparisons and access failures remain in
[PRIOR_ART.md](PRIOR_ART.md) and [SOURCES.json](SOURCES.json). Double collection,
versions, locally discovered operation records, one decision event, lazy
cleanup and specializing observation to a function all have established
precedents. Max-with-tied-XOR and annotated-zero accumulation should not be
advertised as new algebraic laws merely because they are associative.

Further primary sources distinguish inherited concurrency and covering tools
from the proposed residual construction:

- Linux kernel documentation,
  [Sequence counters and sequential locks, version 7.0](https://docs.kernel.org/7.0/locking/seqlock.html),
  introduction and ordinary/latch counter sections, inspected 2026-11-29.
  Ordinary sequence counting accepts matching even counter values and retries
  around an active writer. The present reader can finish while a writer is
  paused midway through installation, because it interprets the partial state
  as the old logical value. It validates its actual incident words, not a global
  start/end version. This comparison is to ordinary counters; the documented
  latch variant already uses two copies to permit interrupted writers.
- Dice, Shalev and Shavit,
  [Transactional Locking II](https://people.csail.mit.edu/shanir/publications/Transactional_Locking.pdf),
  introduction and Section 1.4, PDF pages 1–5, inspected 2026-11-29.
  A global version clock and version-augmented data are established techniques.
  Thus the counter variant cannot claim novelty merely from combining a
  monotone number with local records. This review did not audit TL2's entire
  proof or implementation.
- N. Sauer,
  [Extremal Point and Edge Sets in n-Graphs](https://www.cambridge.org/core/services/aop-cambridge-core/content/view/7D2647CA7CE81FF0E9E00664A4580EA3/S0008414X00042462a.pdf/extremal-point-and-edge-sets-in-n-graphs.pdf),
  Canadian Journal of Mathematics 21 (1969), 1069–1075. Inspected the
  introduction on page 1069 and references on page 1075, 2026-11-29. This primary
  research article states the classical minimum-edge-cover/maximum-matching
  identity and attributes it to Gallai's *Über extreme Punkt- und Kantenmengen*,
  1959, pages 133–138. Gallai's original paper was not obtained. The attribution
  supports calling the relationship classical; it does not replace the explicit
  partial-cover proof above. A separate publisher endpoint for D. Marcu's
  *Minimum covering and maximum matching* returned HTTP 403 and its full text
  was not used.

Additional targeted searches for multiword commit through a last word, atomic
commit anchors and linear-function snapshots did not locate an exact matching
primary construction. Nonprimary mirrors and unrelated patent/search results
were not treated as algorithmic evidence. This limited search cannot establish
worldwide priority or exclude an equivalent construction under other names.

The defensible candidate contribution is the whole proved chain: a fixed local
incidence decoder; elimination of irrelevant phase coefficients; retained
generation evidence despite cancellation; publication through a monotone
generation embedded in a real data edge; and settlement chosen from the logical
residual's cover so that every completed point query again needs only its
incident words. The finite packing, validation and writer-admission premises
are part of that claim. A new theorem about this combination can be valuable
without inventing every component.

## 7. Research-stage disposition

The inspected scalar constructions merit continued theory and prototype work.
No mature-engine performance threshold was applied as an admission test. The
next findings should separately close the following concrete gaps:

- Implement and independently check the restricted owner-color model, including
  validated writer operands and the multi-label counterexample above.
- Test a prepared multi-state increment and record its support, chosen anchor,
  residual cover and actual storage/selection costs.
- Seek bounded generation reuse with a stated reader-pause contract, rather
  than silently resetting a counter after the current finite horizon.
- Investigate overlapping physical writes and state-dependent logical conflicts
  as new admission/representation problems. Disjoint paths alone do not make
  stale swap deltas correct; the earlier counterexample remains in the controls.
- Preserve the remaining dynamic topology, arbitrary-key location, native
  mutation/deletion/reclamation, exact TTL, FnOnce, panic staging and durable
  publication requirements as later stages with their own proofs and receipts.

The immutable arena, counter/anchor prototypes and restricted multiwriter
argument are separate stages of evidence. None should be reported as a
completed implementation of the broader Issue #25 engine goal.

## 8. Follow-up: covering only the observable residual

This is a later mathematical review of the hidden-balancing-coordinate proposal
and its `DYNAMIC_INTERFACE.md` interface. It does not extend the source approval
at the checkpoint in Section 1: no new implementation or checker execution was
reviewed in this follow-up.

Fix the observable vertex set `O` throughout the history. In the prepared-batch
cover argument, only `R_obs = supp(Bq) intersect O` needs a local completion
certificate if the promised cost bound concerns queries in `O` exclusively.
The complete encoded state must still have the correct interpretation, but
unobserved rows need not satisfy the no-additional-anchor-load branch. The
necessary/sufficient cover condition in this decoder grammar becomes

```
R_obs subseteq N({anchor}) union N(cleanup).
```

For one visible replacement `x_v -> y`, reserve a hidden balancing vertex `*`
and let `delta = x_v XOR y`. When `delta != 0`, install that uniform increment
on the path from `v` to `*`, choosing the edge incident to `v` as the final
committing anchor. The observable residual is exactly `{v}`:

- Vertex `v` reads its anchor in its incident footprint and knows commitment.
- Every other visible path vertex has two equal fresh-generation deltas, so
  its maximal coefficient cancels without a phase read.
- Off-path visible vertices retain their earlier local certificates because
  none of their incident words changed.

Induction from the initial clean encoding therefore proves that every completed
visible replacement leaves **all visible point queries local**, with no cleanup.
The unqueried balancing row may retain a nonzero phase-dependent coefficient.
This is harmless: its old anchor predicate stays true when that anchor is later
overwritten by a larger generation. The later generation could only start
after the older one committed. Lazy absorption therefore folds a committed
old delta even when no reader ever obtained a certificate for the hidden row.
No zero-delta pending witness is introduced.

For a nonzero replacement with path length `L`, the writer uses exactly `L`
installation stores, the final one being commit, with zero separate publication
stores and zero settlement stores. Equal-value replacement is a no-op. A
successful visible point read still uses its two incident-word collections;
operand reads, old-word reads, routing and rejected attempts remain charged.
Zero settlement is optimal within this explicit anchor/cleanup decoder family
because an anchor already covers the sole observed residual vertex. This is
not a universal update-cost or synchronization lower bound.

There is an additional useful specialization. Make the hidden vertex the fixed
arithmetic root 0. For `v>0`, its anchor is directly `v-1`. Walk from `parent(v)`
up to the root, installing those non-anchor edges, then install `v-1` last.
This needs no endpoint preflight or allocated path buffer. A coherent partial
installed segment has boundary `{parent(v), current ancestor}`. The first
vertex sees the still-old anchor locally and can decode phase zero; the root
is unobserved. Thus at most **one visible vertex** needs an additional anchor
load in any coherent installation state for this particular order. Once the
segment reaches the root, even that demand disappears. This is a mathematical
state-sensitivity bound, not a bound on speculative loads by rejected staggered
read attempts or a measured prototype result.

The extra coordinate is real storage: `N` unrestricted visible scalars require
`N+1` encoded vertices and `N` edge words, rather than the `N-1` edges for `N`
visible scalars with a fixed total XOR. A newly exposed formerly hidden row
does not automatically inherit the locality guarantee. The result concerns
fixed-capacity prepared scalar replacements with fresh serial generations; it
adds no arbitrary-key locator, growing topology, mutable native value, deletion
lifetime, safe `FnOnce`, durable commit or unrestricted multiwriter theorem.

## 9. Replacement implementation follow-up

This later read-only source review inspected the new balanced constructor,
replacement methods and two added tests in `prototype/src/anchor.rs`, together
with `prototype/src/bin/replacement_evidence.rs`. It extends Section 8's theory
review to those concrete additions; it does not claim that the earlier source
hashes already contained them. Reviewed source SHA-256 values:

| File | SHA-256 |
|---|---|
| `prototype/src/anchor.rs` | `19e100485e8e7c5aeecf0531355688a830045acf1c15a42e4d98141a96b0847c` |
| `prototype/src/bin/replacement_evidence.rs` | `53350e2d9949e8cabe180745a82dd25fccb32095fe6c100ebc44bc7e93fdbbac` |

No implementation defect was found in these additions under the preceding
finite SC contract. `new_balanced` prepends the XOR of the visible labels,
making the full encoded XOR zero and mapping visible position `i` to vertex
`i+1`. The existing constructor limits the total encoded vertex count, so at
most 65,535 visible positions fit this packing. An empty visible slice produces
only the balancing root; it does not create a valid replacement position.

`begin_replace` reads the current completed visible value, computes its XOR
difference from the prepared next value, and checks fresh-generation exhaustion
before shared mutation. It preserves the unfinished-repair guard. For a nonzero
difference, its route starts at `parent(vertex)` and ends at root 0; its separately
stored anchor is exactly `vertex-1`. Consequently the existing install loop
writes every ancestor-path edge except that anchor, then commits by installing
the anchor last. Setting `opposite=anchor` takes the existing postcommit `Done`
branch and introduces no settlement. The route has no allocated path buffer or
endpoint preflight. A zero difference starts in `Done`, so no stores or fresh
generation are consumed. Root 0 remains readable by the generic reader, with
correct balancing-label semantics, but its load cost is outside the visible
locality promise.

The inspected transition test uses **five selected values**
`[0,7,19,257,65535]` across eight visible positions, inspecting visible reads
after every exposed writer store. It checks the one-frontier bound, installation
count, zero settlement/preflight/path capacity, and quiescent locality. It does
not enumerate all 65,536 possible replacement values. The second new test pauses
a reader across three completed replacements and checks a detected retry and
correct result; the arbitrary-pause theorem remains mathematical, not a claim
that this finite test executes every pause length.

The evidence harness exports only the visible initial vector. Both read and
replacement records consistently convert encoded vertex `v` to oracle index
`v-1`, and replacements use their own `kind=replace` and `new_value` fields.
The hidden balancing root is therefore excluded from the direct-array abstract
state rather than accidentally interpreted as a native handle. Scheduled traces
and threaded traces record invocation/response intervals separately from the
internal anchor event. The threaded harness's atomic timestamp RMW is tracing
instrumentation, not part of the algorithm's zero-RMW query count. Count cases
explicitly label atomic payload bytes, visible/encoded capacities and commit
stores already included in data stores.

No tests, compiler or checker were rerun by this review. Generated histories,
the independent replacement oracle's acceptance and new comparative receipts
remain separate evidence and must be reported only after their actual runs.
