# R3 theory review: finite width, physical families and publication scope

Reviewed frozen source checkpoint: `e3044069ffa13af9d0ee42740cb25db460f3d146`.
This review also checks the separately prepared finite-width corrections to
`theory/FUTURE_REFINEMENT.md`. It does not rebind any R1–R3 measurement to
edited documentation or a later implementation. No compilation, test or
benchmark was run for this review. In addition to this new review file,
the root authorized two explicit finite-width premise additions to the
pointer/grouped theory notes as R4 documentation corrections; no runtime
source was changed.

Reviewed arguments:

- [Future refinement](../theory/FUTURE_REFINEMENT.md), §§1–6.
- [Pointer route families](../theory/POINTER_ROUTE_FAMILIES.md), especially
  the larger uniform-capacity theorem.
- [Grouped route control](../theory/GROUPED_ROUTE_CONTROL.md), including
  movement optimality, packed prefix sums and the split transformation.
- [Publication compatibility](../publication/COMPATIBILITY.md), including
  the grouped-count-word hypothesis.

This is an internal adversarial review, not external peer review. The
reviewer authored the publication compatibility note and the native-map
integration; the compatibility section below is therefore an author scope
audit, not an independent second signature on that proof. The other three
mathematical notes were written by other project agents. This review gives
no merge approval, global originality judgment or performance conclusion.

## Finding

The finite-word boundary exposed a real omitted premise in the frozen
future-refinement text. The corrected formulas and counterexample below
resolve that defect. The retained split, fixed-interface information bound,
uniform permutation capacity, grouped movement bounds and grouped split
transformation are sound within their stated models. They do not establish
an arbitrary-capacity, worst-case-fast or concurrently published native
dictionary. No further mathematical blocker was found in those scoped
claims.

## 1. Finite-word defect and its correction

Let hashes have width `w`, the initial tile width be `b0`, the retained tag
width be `t`, and growth age be `d`, so `b=b0+d`.

The retained representation needs `b0+t<=w` and `0<=d<=t`. An eager tag at
the current width instead has only

`t_e = min(t, w-b)`

variable bits, for `0<=b<=w`. The original eager comparison using `t` bits
at every age additionally needs `b0+d+t<=w`. Under the declared conditional
uniformity and selection assumptions, the corrected eager expected false
main-candidate count is `n/2^t_e`.

**Counterexample to the original unqualified comparison.** Take
`w=4, b0=2, t=2, d=1`. The expression `(h>>3)&3` contains only one variable
bit. Its conditional expected count is `n/2`, not `n/4`. This does not
invalidate the retained-routing theorem.

The exhausted-window pair `h1=h0 XOR 2^(b0+t)` also needs `b0+t<w`. At
equality there is no next bit in the `w`-bit hash. That case is exhaustion
of the routing word itself, not evidence that another cached-hash read can
produce a nonexistent bit. A further capacity policy must obtain a new
source of routing information or change the routing contract.

The root's post-freeze correction explicitly supplies both premises,
changes the eager expectation and cost-table width, and records the
four-bit example. Those changes are mathematically correct. They do not
change the source used by the archived experiments.

The analogous concrete schedules now retain the same premise visibly:
one hidden bit plus fifteen explicit bits needs `b0+16<=w`; three grouped
bits plus fifteen explicit bits needs `b0+18<=w`. Writing the specified
hash slices presupposes those bits exist. If fewer exist, their effective
filter widths and any conditional expectations must be reduced accordingly.

## 2. Retained projections: accepted claim and exact boundary

At age `d<t`, `(T>>d)&1` is precisely hash bit `b0+d`, so the proposed
child address follows from the current tile index and the unchanged tag.
The owner/tag association suffices for routing each main record. This
argument applies to arbitrary fixed hash values; no random-hash assumption
is needed for exact routing.

The free-placement main-to-main capacity claim is also correct: one source
tile has at most `K` main owners, and neither of its disjoint children can
receive more than that. It does not apply to old overflow owners, merges,
or a different target family with additional admission restrictions.
Native addresses and values stay stable when ownership handles move, but
directory allocation, owner/tag traffic and overflow work remain charged.

The candidate-count theorem is a separate probabilistic result. It needs
the unused query/resident bits to have the stated conditional distribution,
and main admission not to select on the bits used in that comparison.
Linearity of expectation does not need independence among residents; the
formula for at least one candidate does. Neither formula counts physical
cache misses, and neither bounds adversarial full-hash collision chains.

The `t>=d+f` information bound is valid for the declared fixed interface:
hold every other accessible field and physical arrangement fixed while
independently realizing route/filter pairs. It is not a dictionary lower
bound after owner permutations, grouping, another header word, or a
different accessible encoding are allowed.

## 3. Native pointer families and the larger capacity theorem

Distinct live, nonzero native-node addresses provide an exact ordered
identity universe even when all tags and full hashes collide. They must
remain associated with their own tags and owning handles. Full-key
equality still resolves dictionary membership; pointer rank is not a
replacement for it.

For `m` slots and `n` live distinct addresses, there are
`P(m,n)=m!/(m-n)!` injective placements. Full occupancy gives the necessary
condition `m!>=2^(bm)` for `b` independent bits per owner. The proof of
sufficiency is valid: the geometric mean of the largest `n` factors of
`m,m-1,...,1` is at least that of all `m` factors. Thus the full-capacity
inequality implies `P(m,n)>=2^(bn)` at every lower occupancy. Ranking
placements in sorted-address order supplies an exact inverse decoder.

Consequently the stated three-bit capacities at `m=20` and `m=24` are
correct. They do not imply cheap transition plans. Re-encoding changes at
most `m-1` survivor identities simply because there are at most `m-1`
survivors, while cycles can require additional executed handle transfers.
The inherited two-survivor vacancy-transfer theorem belongs to the
quartet family; it does not extend to the general enumerative construction.

For the integrated quartet map, a main deletion followed by an overflow
promotion can compose two local controller actions. Each may transfer two
survivors, for up to four survivor-transfer events, in addition to placing
the promoted owner. The whole map operation must not inherit a two-transfer
claim from either action alone.

Sequential address reuse after removal does not violate the ordered-live-set
model. Concurrent reuse, freeing a sampled node, process restart or
relocation of allocations changes the identity/lifetime contract. They
require a separate protocol or re-encoding; the static capacity theorem
supplies neither. The nonzero-sized `Node` condition excludes zero-sized
allocation identities that would not provide distinct addresses.

The explicit one-bit same-layout control and grouped forty-bit control are
essential: this representation already has a spare eight-byte scalar
field. Removing explicit per-owner bit fields does not itself remove a
cache line or establish a physical-cost advantage.

## 4. Grouped control: accepted optimality and split obligations

The eight five-bit counts represent every class population totaling at
most 24. The count-vector cardinalities and their 22-/24-bit information
budgets are correct; the chosen forty-bit code trades space for arithmetic.
In the base-32 prefix product, every coefficient is at most 24. Thus there
are no carries, and wrapping multiplication preserves the required low
forty bits. The lane-mask shifts never exceed 48.

The movement lower bounds are endpoint bounds inside the compact,
class-ordered family. On insertion, the first owner of every nonempty
later class lies outside its required new interval, so each is forced to
move. On deletion, its last owner is similarly forced; the deleted class's
old tail is additionally forced when a nontail was removed. The proposed
controllers move exactly these distinct identities into vacancies. Their
seven/eight bounds and within-family optimality are sound. They are not
global movement or CPU-time optima, and the documented counterexample to
pointwise dominance over permutation encoding is valid.

For a split, selecting classes by parity and replacing `g` with `g>>1`
preserves the order of both child subsequences. Repeating this consumes
the three class bits while preserving the separate fifteen tag bits.
Main-to-main occupancy again cannot exceed the original capacity. Old
overflow and reverse merges remain separate obligations.

**Required age/width invariant for a future map integration.** After `d`
splits, for `0<=d<=3`, the remaining query class is

`g_d = (h>>(b0+d)) & (2^(3-d)-1)`.

It is not a fresh three-bit class at the new directory width. For example,
take `h=2^(b0+3)`: the initial class is zero. After one split the child
stores it in remaining class zero. A query that recomputes three bits at
`b0+1` obtains class four and can falsely reject the present record. The
proof's `g>>1` rule avoids this; an implementation must carry or derive
the same age/remaining width for queries and updates. That metadata and
any root publication are part of the physical contract.

Class interval emptiness establishes only main-region exclusion. Overflow
can contain the same exact class or full hash and must still be considered.
The `n/2^18` candidate expectation also needs independent uniform class/tag
information conditioned on tile/admission. It is not an adversarial bound.

The local fixture explicitly accepts an independently supplied class per
insertion. Reusing a serial key with a changed class is a matched local
retagging workload, not unchanged-key deterministic-hash map churn. Its
timed common tag lookup does not measure the independently verified class
interval lookup. The document now keeps both boundaries explicit.

## 5. Publication scope audit

The adaptive release-prefix proof is valid with all of its premises:
one total writer order; Release installation of every sampled complete
word; no per-address repetition including initialization in the admitted
generation horizon; Acquire first samples; memoized deterministic routing;
all first samples before all Relaxed validations; and protected lifetimes.
The maximum sampled writer source imports its prefix before every
validation. Equality plus nonrepetition forces every sample to equal the
corresponding latest word in that prefix. Deterministic trace induction
then handles the adaptive footprint.

This proves an observation of one coherent prefix. The decoder must
already be valid after every physical installation. The restricted history
statement does not become arbitrary multicomponent or physical-clock
linearizability. The finite integer model is not an exhaustive Rust/C++
weak-memory checker or an implemented native publication protocol.

The single-store terminal-coverage lemma is also sound: if two states
differ only at one word and return different answers, both deterministic
query paths must read that word. It is a necessary condition at atomic-word
granularity. Pure relocation changes no logical answers, so that lemma is
vacuous and does not rule out mixed-route false misses.

The grouped-count connection remains a hypothesis. Forty count bits plus
twenty-four stamp bits may reuse an observation location that an interval
query already reads. It does not remove version updates, exhaustion,
validation or retry costs. The common-cover assertion applies to the
declared query path that actually samples that word; a lazy alternative
path needs its own coverage proof. The terminal-coverage lemma constrains
queries whose answers change at that commit, not every unchanged negative
answer. For example, prepublishing a new tag could force affected queries
through a nonempty tag-mask branch that then reads counts. No inherent
incompatibility between SIMD-first filtering and publication is asserted;
the complete actual paths still need a construction and proof.

Two independent gaps must remain explicit:

1. A stamped count word alone does not establish the adaptive lemma's
   no-repeat condition for every owner/tag word. Handles can return to a
   slot even without allocation reuse, and tag values repeat routinely.
   Either the complete relevant words satisfy the lemma's provenance
   premise or a different protocol needs a different proof. Count
   repetition after delete/reinsert also forbids treating raw counts as a
   version; a finite stamp cannot silently wrap under a paused reader.
2. Moving a class's first owner beyond its old interval and clearing the
   source before committing new counts creates a coherent false-miss
   state. Validating unchanged old counts cannot repair it. Copying old
   observations until commit may be part of a repair, but duplicate owning
   `Box` values, unsafe pre-validation dereferences and racing plain SIMD
   loads remain invalid. Node protection must precede dereference or
   reference-count acquisition; later validation is too late.

The existing compatibility note already labels native publication as
unimplemented and retains these decoder/lifetime obligations. That boundary
is necessary. The present sequential exact-key/native-value evidence and
the publication argument are useful separate results; combining their
claims does not constitute a concurrent dictionary proof.

## Disposition

The root's R4 `REPORT.zh_CN.md`, §§3 and 6, was additionally checked for
scope. Its family-specific capacity/movement claims, conditional candidate
counts and prefix-observation result agree with the reviewed proofs. Two
wording corrections were sent to the root: index the next split after
`d` completed splits, and describe grouped forced movers as owners whose
old positions lie outside their new intervals. The report's explicit
unimplemented-native-concurrency boundary is necessary and correct.

Accept the corrected finite-width mathematics and the bounded family
results under the premises above. Preserve the original source/data
checkpoints and retain the finite-width counterexample as an explicit
erratum. Keep native concurrent publication, arbitrary future growth and
complete-map grouped integration as outstanding constructions. No result
reviewed here establishes worldwide originality, a leading-dictionary
performance boundary, or readiness to merge the research branch.
