# Region certificates: spend permutation information on a necessary routing bit

Issue #34. This is a new candidate after the compiled #26 representation,
the explicit-63 counterexample and the measured decoder costs. It changes
what the physical arrangement encodes: full descriptor words remain explicit;
the arrangement carries one necessary **regional continuation certificate**.

Pair-order encoding itself is established. Franceschini and Grossi's primary
manuscript, [*Optimal Implicit Dictionaries over Unbounded Universes*,
Section 2.1](https://pages.di.unipi.it/grossi/PAPERS/jfit.pdf), describes encoding
bits by ordering pairs of distinct keys. That section was opened and read for
this step on 2026-11-29. The candidate below does not claim to invent that
method, implicit dictionaries, group probing, or overflow certificates.

The new-to-project work is the explicitly charged variable-occupancy region
family, its exact native-owner transitions, the fused two-vacancy deletion
controller, and its use to remove a measured unnecessary identity-decoding
dependency. A broader originality claim requires further prior-art review.

## 1. Exact physical model and legal states

A region has `m>=2` slots. A live descriptor contains an unchanged complete
word `w` in a totally ordered universe and an opaque native owner `T`.
Live words in one region are distinct. The logical state is a map of word to
native owner, plus an independent Boolean certificate `b`.

The prototype specializes to four u64 words and four `Option<T>` owners:

\[
\texttt{words:[u64;4]},\quad\texttt{slots:[Option<T>;4]}.
\]

For a one-word niche owner such as `Box<Record<V>>`, the instantiated
`CertificateCell<Box<Record<V>>>` has size and alignment both **64 bytes** on
the measured 64-bit target. The Box itself is one word. A generic `Option<u64>`
does not meet this one-line layout condition. No owner needs Clone or Copy;
payload bytes never serve as metadata.

Let `n` be the number of live slots, derived from owner occupancy. Legal
representations are:

| Occupancy | Live-slot shape | Certificate decoder |
|---|---|---|
| `n=0` | all slots empty | `words[0]` is canonically 0 or 1 and stores b |
| `n=1` | the sole descriptor occupies slot b, either 0 or 1 | its slot position is b |
| `n>=2` | live slots are the prefix `0..n-1` | `b = [words[0] < words[1]]` |

Inactive word bytes are unconstrained except the empty region's certificate
word. They cannot create a record: every lookup intersects its word-equality
mask with owner occupancy. Empty regions may have `b=1`; an empty local region
does not imply absence of keys placed later on a global probe path.

**Static coverage.** An empty region writes its Boolean. A singleton uses one
of two positions. With at least two distinct words, their first-pair order can
be set either way; all other words occupy the remaining prefix positions.
Thus every logical map of size at most m and either certificate has a legal
representation. The full capacity is m, with no reserved owner slot.

This representation is not zero metadata in a literal byte sense. It uses
owner occupancy and one existing inactive word when empty. It allocates no
additional per-region field and retains all bits of every live descriptor.
The role of m>=2 is real: with a single full slot, fixed complete-word and
unchanged opaque-owner fields have no ordering/position freedom to represent
an independent Boolean in this model.

### 1.1 Reachability: the represented quotient and the complete field image

Let F be the legal physical family above. Identify two members of F when they
have the same live word-owner pairs at the same slots and the same certificate,
ignoring inactive word contents except the canonical empty certificate word.
This is a quotient of physical states, not permission to overlook those bytes
when claiming exact raw-state reachability.

**Quotient reachability theorem.** Every member of F modulo this equivalence
is reachable from `new()` using insertion and a certificate change. Set the
desired b while empty. For a singleton, insert its sole descriptor into slot b.
For a target prefix `d_0,...,d_(n-1)` with n>=2, first insert d_b, then
d_(1-b). The target first-pair order is the unique order having comparison b,
so the singleton insertion rule puts both descriptors in their target slots
without moving the first descriptor. Append the remaining target descriptors
in slot order. This constructs every legal live permutation and certificate
for every m>=2, with each native owner supplied exactly once.

**The full field image has a strictly smaller reachable set.** Let R be the
completed states reachable from `new()` through the specified controller,
without direct external writes to its fields. Then R is a subset of F and its
quotient covers all of F's quotient, but R is not F. In every reachable
singleton with b=true and live word x in slot 1, the inactive first word d
satisfies

\[
d\le x\quad\text{or}\quad d=1.
\]

To prove this invariant, examine the last transition into that singleton:

- Inserting into an empty true cell leaves its canonical `words[0]=1`.
- Flipping a false singleton to true copies x from slot 0 to slot 1 and leaves
  the inactive source word equal to x.
- Deleting from a true two-record cell starts with words x_0<x_1. Deleting
  x_0 leaves d=x_0<x_1; deleting x_1 moves x_0 to slot 1 and leaves d=x_0.
- A no-op request preserves the invariant. No other completed transition can
  enter a true singleton.

Consequently, the physical image with live word **0 in slot 1** and inactive
`words[0]=2` is legal but unreachable. It still has a well-defined true
certificate and exact membership, and every permitted operation on it has a
legal successor. The tests deliberately admit arbitrary inactive words, so
their closure domain is broader than the operational orbit.

We retain the reduced stores rather than adding writes to make a stronger
reachability claim true. In particular, no statement below calls the whole
legal raw-byte family a single reachable orbit. For a concrete one-word niche
layout, the counterexample differs in an actual u64 field, independent of any
language-level padding convention. It is preserved separately as F4 in
`COUNTEREXAMPLES.md`.

## 2. Local queries require no identity reconstruction

A word query compares the complete word with every slot word and masks out
empty slots. Distinctness gives at most one candidate. The corresponding
owner can be borrowed directly; no rank normalization, hidden home bit,
permutation table, or plan table is read.

For `n>=2`, certificate reading uses one comparison of two word fields already
in the queried region. Singleton and empty cases have their explicit decoders
above. For the four-slot 64-byte representation, no second cache line is
required for this certificate. This is a distinct-address claim. It does not
promise that every field remains in a register, that the line hits L1, or that
one physical bus transaction implements the operation.

The certificate remains separate from exact membership. If the global map
uses complete u64 keys, the local query is already an exact-key query. If its
descriptor is a full 64-bit hash of an arbitrary key, matching the hash only
selects an external exact-key collision fibre; full key equality still decides
identity. Section 7 states that boundary precisely.

### 2.1 C8: a two-owner-field certificate reader

The original getter constructs the complete four-slot occupancy mask and
switches among its admitted values. Keep that getter and every mutation path
unchanged as a control. A second getter reads only the first two owner
occupancy predicates p_0 and p_1 and the first two word fields w_0 and w_1:

\[
C=(p_0\land p_1\land [w_0<w_1])
\lor(\neg p_0\land(p_1\lor[w_0\ne0])).
\]

This formula is exactly equivalent over the entire legal physical family,
including inactive word images that cannot be reached from `new()`:

| Legal occupancy | p_0,p_1 | Reduced expression | Required certificate |
|---|---|---|---|
| Empty | 0,0 | `[w_0!=0]` | Canonical empty Boolean |
| Singleton in slot 0 | 1,0 | false | false |
| Singleton in slot 1 | 0,1 | true | true |
| Prefix with n>=2 | 1,1 | `[w_0<w_1]` | First-pair comparison |

These are all admitted shapes. At n=0, the formula ignores w_1 and requires
only the already stated canonical w_0. At n=1 it ignores every word value in
the final result, so any inactive garbage, equality with the live word, and
zero or maximum live keys remain valid. At n>=2 both first words are live and
distinct; later words and owners have no influence. Thus the equivalence is
universal for arbitrary inactive u64 contents, not an extrapolation from the
finite test alphabets. It makes no promise for illegal occupancy shapes.

The source uses Boolean bitwise operations, with no occupancy-mask construction
or switch in the new getter. This reduces the declared dependency set from
four owner fields to two. It does not prove fewer physical line reads, retired
instructions, branches, or lower time: both readers use one existing region,
the caller may already have loaded occupancy while matching a key, and compiler
inlining or common-subexpression elimination can change the generated code.
The C8 comparison changes only which getter an embedded-certificate query
calls. Mutation planning and execution continue to call the original getter.

Finite and non-Clone history tests compare both readers before and after every
applicable operation. An additional 15,264 checks cover all 212 live-position
arrangements, two ordered native label alphabets and 36 combinations of
inactive first-word/second-word garbage, including the legal but unreachable
F4 image. The static wrappers in `verification/certificate_codegen.rs` retain
both getters with `inline(never)` only to expose their separate compiler
output; their instruction listings are not the benchmark's inlined code or
hardware-retired instruction counts.

The standalone Rust 1.100.0 default-target compilation produced the following
static evidence, preserved in `results/c8-certificate-assembly.txt` and bound
to source/compiler/rlib hashes in `results/c8-certificate-codegen.json`:

| Static wrapper property | Original reader | Two-owner-field reader |
|---|---:|---:|
| Instructions across every emitted block | 55 | 14 |
| Object symbol code span | 221 B | 45 B |
| Conditional branches | 1 | 0 |
| Indirect jumps | 1 | 0 |
| Conditional moves | 0 | 1 |
| Jump-table data | 64 B | 0 B |
| SIMD constant data | 48 B | 0 B |

The original count includes its invalid-state panic path and all four return
blocks. The table sizes do not specify linked cache-line placement. The new
wrapper has one straight-line body and a conditional move. This establishes a
concrete generated-code difference for these wrappers; the benchmark remains
the test of whether it helps the optimized map. No native-CPU tuning flag was
used for this standalone evidence. All four extended Rust tests passed;
`verification/c8_cell_receipt.json` and `results/c8-cell-test.log` retain the
executed commands, raw outputs, source hash and test executable hash.

The required same-wrapper `-C target-cpu=native` control **substantially reduces
the original reader's cost**: its emitted body is 28 instructions and 97 bytes,
with occupancy extraction implemented by `vmovdqa`, `vptestmq` and `kmovb`.
The 48 bytes of SIMD constants disappear. The 64-byte jump table and indirect
jump remain. The new reader remains 14 instructions and 45 bytes, without
a jump table. The native original listing contains one conditional branch,
but its preceding `xor/test` sequence sets that branch's condition to false;
it must not be described as an observed unpredictable branch.

These native artifacts are `results/c8-certificate-assembly-native.txt` and
`results/c8-certificate-codegen-native.json`, with the compiler's native target
configuration, source/compiler/rlib hashes and exact compile command. The
default-target 55-instruction result is therefore not a lower bound imposed
by the representation on a modern CPU. Runtime attribution requires comparing
old and new variants **within the same compiler target settings**, and the
generated standalone wrappers still do not establish the inlined map's cost.

## 3. Changing the certificate without changing the map

If the requested b equals the current certificate, do nothing. Otherwise:

- At n=0, write the new Boolean in `words[0]`.
- At n=1, move the sole descriptor into the other first-pair slot.
- At n>=2, swap the first two **complete descriptors**, keeping word-owner
  association. Distinct words make the comparison reverse.

Each result is legal and represents exactly the same map. At n>=2 two
surviving identities change position. A conventional source-level swap uses
three descriptor transfers through a temporary; those are not two literal
vacancy transfers. The code swaps the two word fields and the two owner fields
under exclusive access. It does not expose the intermediate association.

Box pointees never move. Register/stack temporaries used for ownership are not
additional persistent record slots, and their existence is not presented as
zero work. Publication to concurrent readers requires the caller's lock or a
separately proved protocol.

## 4. Insertion preserves the old certificate with at most one survivor move

An existing-word or full-region request rejects the incoming native owner
unchanged. Otherwise read the old certificate before changing membership.

- At n=0, put the new descriptor directly in slot b.
- At n=1, let x be the old word and y the new word. Choose the new word's
  final slot as `[(y<x) XOR b]`; the old word takes the other slot. If the old
  descriptor is not already there, move it once into that vacant slot, then
  place the new descriptor. The resulting first-pair comparison is b.
- At `2<=n<m`, append the new descriptor at slot n. The first pair and its
  certificate remain unchanged.

This uses at most one direct surviving-descriptor vacancy transfer, only in
the singleton case. It does not temporarily place the new descriptor and then
swap an old one unnecessarily. The new record's own placement is separately
charged. Word magnitude is irrelevant; zero, maximum u64, and arbitrary ordered
labels obey the same comparisons.

## 5. Deletion preserves the certificate with at most two vacancy transfers

A missing-word deletion leaves the entire representation unchanged. For a
present word, retain the exact removed native owner for the return value and
let s be its former physical slot.

- At old n=1, the region becomes empty. Write b to `words[0]`, including when
  b is true. No survivor remains.
- At old n=2, move the sole survivor to slot b if necessary. The destination
  is the just-created hole; at most one survivor transfers.
- At old `n>=3`, let t=n-1 be the last slot. If s=t, no repair is needed. If
  `s>=2` and s differs from t, move the last descriptor directly into the hole.
  The first pair remains unchanged.
- If `s<2`, compare the last word with the other first-pair word. If placing
  the last word directly into s would give comparison b, do that one transfer.
  Otherwise first move the other first-pair descriptor into s, then move the
  last descriptor into its newly vacated slot.

The last case is a fused repair plan. Its two moved survivors are distinct,
and each moves exactly once into a vacancy. The resulting prefix has size
n-1 and its first pair has comparison b. A greedy tail-fill followed by a
swap would execute four source-level transfers; the fused plan executes two.

**Closure theorem.** For every m>=2, every legal representation and every
legal insert/delete/certificate-change request has the above exact successor.
Membership and returned native values are preserved, including every low
occupancy and repeated operation. Initialize empty with either Boolean and
apply induction. This parameterized proof does not extrapolate a performance
or global lookup guarantee from four slots.

### 5.1 Minimum changed-survivor endpoint within this family

Within the admitted live-slot family, the controller minimizes the number of
surviving descriptor identities whose final slot differs from their initial
slot, for every request and every m>=2. This narrower objective is useful as a
bound, not a replacement for the hardware costs in Section 6.

For insertion, zero changes is optimal whenever the controller achieves it.
The singleton-to-pair case has a unique legal order for the two words and b;
if the old descriptor is not in its required position, that survivor must move.
For deletion from one or two records, the surviving singleton's slot is fixed
by b, so the controller's zero or one change is forced. At old n>=3, deleting
the tail admits zero changes. For any other deletion, the old tail descriptor
must leave the slot outside the new prefix. If exactly one survivor changed
position, the only possible endpoint would move that tail into the deleted
slot. When its first-pair direction is wrong, every legal endpoint therefore
changes at least two survivors; the fused two-vacancy plan attains that bound.

A changed certificate on a singleton forces its one identity to move. With
n>=2 and fixed membership, a nonidentity permutation cannot move exactly one
identity; at least two must move, and exchanging the first pair attains two.
Empty and unchanged-certificate cases move no survivors. Rejected insertion
and missing deletion are also zero-change endpoints.

The two-survivor deletion bound is tight already with m=3: begin with the true
prefix `[0,1,2]` and delete 0. The sole one-change endpoint `[2,1]` has the
wrong certificate. Moving 1 into slot 0 and 2 into slot 1 gives `[1,2]` with
two changes. This theorem does **not** establish minimum executed transfers,
field writes, instructions, latency or coherence traffic. It also does not
compare against different legal families or additional persistent state.

## 6. Field-write model, line locality and native address stability

Let `a=sizeof(Option<T>)`; a descriptor occupies `8+a` bytes. The model counts
cell field widths written by source code, not allocator writes, owner moves
through registers, retired store instructions, coherence messages or DRAM
writeback. Inactive word fields are not cleared unnecessarily.

| Local action | Distinct moved survivors | Source-level survivor transfers | Modeled cell field stores when a=8 |
|---|---:|---:|---:|
| Insert, n=0 or n>=2 | 0 | 0 | 16 B |
| Insert, worst singleton transition | 1 | 1 | 40 B |
| Remove, worst transition | 2 | 2 | 56 B |
| Certificate unchanged | 0 | 0 | 0 B |
| Certificate flip, empty | 0 | 0 | 8 B |
| Certificate flip, singleton | 1 | 1 | 24 B |
| Certificate flip, n>=2 | 2 | 3, including a temporary | 32 B |

A vacancy transfer writes its destination word/owner and clears only its
source owner: `8+2a` bytes. An insertion additionally writes `8+a`; deletion
erases `a`, plus eight bytes when it must establish the empty certificate.
A first-pair swap writes two descriptor field sets, `2(8+a)` bytes. Temporary
transfer counting and cell-field write counting intentionally differ.

All four-slot local writes lie in one aligned line. In the general m-slot
construction, the two-transfer deletion touches the first-pair region and
the tail, or the deleted slot and tail; this is not a claim that an arbitrary
m-slot region remains one cache line. The four-slot hardware specialization
must be measured with its actual layout and alignment.

With Box owners, neither these transitions nor directory relocation change
the native pointee addresses. A shared borrow still prevents exclusive cell
mutation in safe Rust. Allocation, fragmentation, collision-fibre traversal,
global resize, exact counter maintenance and synchronization remain outside
these local write bounds and must be measured separately.

## 7. Full hashes, arbitrary keys and global routing obligations

For a generic arbitrary-key map, one descriptor represents **one distinct
full 64-bit hash**. All complete keys with that same hash are retained in an
external native collision fibre, with explicit full-key equality. That keeps
the distinct-word premise valid even under an adversarial constant hasher.
Different full hashes remain different descriptors; unlike the explicit-63
control, the new construction discards no fingerprint bit.

For the exact-u64-key map, the descriptor is the complete key itself. Its
native owner need not duplicate the key. The same representation therefore
serves an actual exact identity rather than an unused auxiliary hash bit.

The local certificate can mean `P_i>0`, where P_i is the exact number of
directory fibres whose probe path crosses out of region i. Insertion/removal
updates those side counters and asks the affected region to set its Boolean.
The local family proves the encoding update, not the truth of the counter.
That truth requires the global path-accounting invariant.

Precisely, in a directory of N regions, a resident descriptor with home h and
destination j contributes one to every region in the cyclic path from h up to
but excluding j. The path is the bounded forward route used for placement;
when h=j it is empty. P_i is the sum of these contributions, and the encoded
bit is maintained equal to `[P_i>0]`. Inserting a new descriptor increments
exactly the regions it crosses before placement. Deleting it decrements the
same strict home-to-destination path. Moving or swapping descriptors **inside
one region** changes no destination and therefore no path contribution.
Rebuilding recomputes homes and paths under the new geometry. Adding or
removing a key within an existing nonempty exact-hash collision fibre changes
neither its descriptor nor its contribution.

**No false stop.** After checking local exact membership, a query may stop at
a zero certificate. If its descriptor existed later on that query's bounded
home-to-destination path, that descriptor would contribute at least one to the
stopping region, contradicting P_i=0. This proves safety of stopping; it does
not prove eventual encounter with a zero. The full-circle bound below supplies
termination even when all bits are positive. Certificate updates and local
membership updates are published together under the caller's exclusive access;
the sequential proof does not authorize intermediate states for racing readers.

As the two-region counterexample already established, every P_i can be
positive while slots remain free. Global negative queries must therefore
stop after a complete circle as well as when a zero certificate is found.
An empty local region may still have P_i>0, which is why its Boolean cannot
be erased. Removing the last record preserves b; rebuilding derives fresh
counts rather than carrying old certificates into new routing geometry.

Consuming iteration returns entries in their original physical slot order.
This lets a map stage all fallible hash computations before moving any owner
and pair that staged sequence with the consuming drain. Repeatedly deleting
entries to drain a region would reorder survivors and is not equivalent.

TTL, FnOnce staging, synchronous persistence and multiwriter publication do
not follow from this representation. The cell alone is sequential. A global
map may supply ordinary locking and native deadline checks, with those costs
and semantics reported rather than credited to the implicit bit.

## 8. What changed scientifically, and what must be compared

The earlier family solves the harder task of retaining one hidden identity
bit for every descriptor. It remains a valid positive mathematical result.
For the measured role, that much hidden identity reconstruction was not
necessary. Encoding the one routing certificate directly allows queries to
read complete words and native owners without that decoder dependency.

The packed prefix, pair-order bit, native Box ownership and group router each
have established antecedents. This candidate is evidence about a new physical
cost formulation and a closed region protocol developed here, not proof of a
new-to-the-world dictionary or a worldwide hardware optimum.

Required comparisons include the full-word explicit control, the previous
identity-orbit variants, hashbrown with equal stable owner semantics, and a
control that keeps the **same certificate-maintaining physical layout** but
reads its side counter for continuation. The latter separates read-location
benefit from packed-prefix layout and update behavior. Generic arbitrary-key
experiments must also retain the explicit-63 strong control.

Hardware timing remains a separate gate. Certificate decoding may save a
dependent read, while flag maintenance can rearrange descriptors and add
coherence traffic on probe paths. A local theorem cannot decide that tradeoff.

## 9. Executed local validation

The initial C7 version of `prototype/src/certificate_cell.rs` was independently
compiled with safe Rust **1.100.0**, Edition **2024**. Its finite test
reconstructs all 212
admitted live-position arrangements over five ordered words: two empty
certificates, ten singleton arrangements, twenty two-record, sixty three-record
and 120 full arrangements. It supplies one hostile inactive-word pattern,
overriding live fields and the empty certificate word as required; it does not
enumerate all possible inactive u64 contents.
Across two native label alphabets including zero and maximum u64, it checks
**8,480** query/insert/delete/certificate requests, exact native returns,
unchanged pointee addresses, preserved certificates and slot-order drains.

A further 20,000-request sequence mixes membership changes and certificate
flips with non-Clone native payloads, checking every surviving native address
and exactly one destruction per created object. A separate layout/cost control
checks 64-byte size/alignment, rejects `Option<u64>` as a one-line owner layout,
and distinguishes two changed identities from three temporary swap transfers.

All three initial standalone Rust tests passed. The coordinating checkpoint binds the
source, compiler, test executable and retained receipt. These checks support
the parameterized proof; they are not a proof-assistant artifact or a claim
that the global map and hardware timing have already been accepted.

The independently written `verification/certificate_review_oracle.py` checks
212 admitted live-position states and 2,968 requests, enumerating 20,228 legal
successor endpoints. It confirms the controller's minimum changed-survivor
endpoint in every checked case without calling its Rust vacancy executor.
Its receipt is `results/certificate-review-oracle.json`; the standalone Rust
receipt is `verification/certificate_cell_receipt.json`. These finite checks
do not assert that all arbitrary inactive-word assignments are reachable.
