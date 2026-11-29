# Fixed chord: independent scope and information-cost review

Issue #25, direct follow-up to accepted checkpoint C9
`469ab19faa2f0be27a2032b155667f7803f1b263`. This is a mathematical and
source-reading review, not a new Rust implementation, executed experiment,
performance comparison or worldwide-priority finding. No new web search was
needed: the previously recorded primary-source boundaries in `PRIOR_ART.md`
remain in force.

**Qualified result:** no counterexample was found under the fixed-layout,
single serial writer, shared fresh generation, no-cleanup/no-abort local-seal
contract. The construction pays for an extra coordinate that changes which
logical residuals one final local cell can cover. It does not supply arbitrary
transaction footprints or uncharged multiwriter admission.

## 1. Algebra and the exact minimum being claimed

With visible leaves u,v, hidden root h and chord f, the augmented decoder is
`A=[B | e_u+e_v]`. All scalar additions below are XOR. Initially the chord
symbol is zero, but both endpoint footprints include it from initialization.
The fundamental cycle gives

```
k_f = P_u + P_v + f,       A k_f = 0,
q_epsilon = delta_u P_u + delta_v P_v + epsilon k_f.
```

For exactly one chord these are all increments with the desired residual:
once its coefficient epsilon is chosen, injectivity of the tree columns
uniquely determines the tree correction. The kernel has one scalar-word
parameter; this is the classical cycle-space fact, not a new algebraic claim.

Taking epsilon=delta_u leaves
`q=(delta_u XOR delta_v) P_v + delta_u f`. Its residual is
`delta_u e_u + delta_v e_v + (delta_u XOR delta_v)e_h`.
The final chord therefore observes every changed visible row. The balancing
root remains outside the public read domain.

The support minimum in `theory/PAIRED_CHORDS.md` is correct with its stated
restrictions. Let d be the LCA depth and a,b the two exclusive leaf-branch
lengths. Distinct leaves ensure a,b >= 1. For nonzero epsilon the exact support
is

```
1 + d[delta_u != delta_v]
  + a[epsilon != delta_u] + b[epsilon != delta_v].
```

When both target deltas are nonzero and unequal, choosing epsilon equal to
one delta removes exactly that exclusive branch; any other nonzero epsilon
keeps both. The minimum is `1+min(depth(u),depth(v))`. Equal nonzero deltas
give one chord store. These are exact minima only for this one-chord graph,
nonzero final-chord seal, and once-per-nonzero-cell installation grammar.
Multiple chord parameters, different layouts or other publication rules are
not covered. Both-zero and exactly-one-zero requests are normalized separately;
the ordinary single-target route is a valid choice, not a claimed unrestricted
optimum for the latter case.

## 2. Why old chord terms do not invalidate the local seal

The sufficient condition from `SEAL_REVIEW.md` is
`supp(Aq) intersect visible_rows subseteq N(final_cell)`. It holds for the
paired transition and for each admitted ordinary single-target transition.
It does not require equal deltas on every installed cell or an acyclic graph.

At a coherent row with maximum generation G, any older generation committed
before G could start. If G committed and the row has nonzero residual, the
coverage condition places its final sealed word in that row. That word cannot
have disappeared while G remains the local maximum: an overwrite would expose
a larger generation, and cleanup and same-generation rewrites are excluded.
Otherwise the complete generation-G residual at that row is zero. Thus the
existing local formula remains sound through arbitrary admitted single/pair
alternation, including old nonzero chord terms. Whole-word double collection
and nonrepeating identities supply the same accepted-read interval as before.

This reasoning requires **one common serial generation sequence for tree and
chord operations**. Independent pair counters do not establish domination.
The final chord must be installed after every compensation-path cell. Readers
and writer operand preparation must include the chord in the full row. The
existing tree-only Rust `incident` calculation is not an implementation of
that augmented row, so its previously accepted tests do not certify this API.

## 3. Costs that remain real

| Item | Required accounting |
|---|---|
| Storage | One additional atomic word per fixed pair, plus any immutable pair/slot metadata. The previous minimal tree-cell count no longer applies. |
| Discovery | A leaf must find its chord from its own public identity. A table lookup, stored pointer or arithmetic matching rule must be specified and charged. |
| Row reads | Paired leaves have two coded cells. The uniform double-collect reader uses four atomic loads per attempt there; other rows retain the at-most-six bound. Retries and discovery accesses remain extra. |
| Word width | The scalar model can retain `base16, delta16, generation31, seal1` in 64 bits. Fixed addressing avoids an in-word partner pointer, not the need for address information. |
| Operands | Two current endpoint values must be obtained through the augmented rows before deltas are prepared. Naive separate leaf reads touch four words, with the shared chord read twice; reuse or deduplication needs its own implementation accounting. |
| Stores | The stated bound counts nonzero coded-cell installations only. It excludes operand loads, old-word loads for absorption, generation bookkeeping and route preparation. |
| Routing | Choosing the shallower endpoint needs depth information or computation. A parent walk can install the compensation path with constant scratch; root-to-leaf order is not necessary for correctness when the chord remains last. |
| Progress and lifetime | The original finite no-wrap horizon, stable cells, no abort, serialized writer and retrying readers remain. No native reclamation, crash recovery or conflicting-writer progress theorem follows. |

A fixed matching of leaf pairs preserves the row-degree limit while adding a
word per pair. Arbitrary on-demand partners do not inherit that bound: more
chords can increase row degree, storage and directory cost, and runtime layout
changes require a separate discovery proof.

## 4. What this establishes relative to existing techniques

The useful interpretation is **paid encoding redundancy and kernel selection
to change final-cell observation coverage**. The tree plus chord admits two
physically different repairs of one logical residual, and one can select a
repair whose final store is observed at both changed endpoints. This extends
the already stated local-seal theorem rather than inventing cycle spaces,
optimistic validation, version tags or a new hardware atomic primitive.

In the present toy, two 16-bit values also fit in one ordinary 32-bit or 64-bit
atomic word. A direct fixed-pair representation can replace an arbitrary
prepared pair with one store under the same sole-writer conditions. Therefore
the chord's one-store equal-delta case is **not** evidence of outperforming
ordinary packed atomics or general multiword algorithms. Wider native values,
changing participants, native object lifetime and multiwriter conflicts require
additional constructions and evidence. The contribution under review is the
representation/proof relationship and its exact charged support, not such a
performance conclusion.

## 5. Evidence boundary of this review

The following snapshots were read; no checker or Rust test was executed by
this reviewer for this follow-up:

| File | Reviewed SHA-256 |
|---|---|
| `HYPOTHESIS_CHORD.md` | `2b7ff9b55bb714a806f867ac0f7c67d4740fe55597b3b323031d386648cfe4ff` |
| `theory/PAIRED_CHORDS.md` | `4cdf38f56ef07e6e9ff48e4f9e6b93c5e5987612525b9089e97e8d70fa7e52fd` |
| `checker/paired_chords.py` | `cf3bcf62727ef58019e3f8628a1e232bc3af1308e9c4d37dbd5e54504024dcc2` |

The hypothesis hash above binds the original pair-only text, before the later
`Parameterized fixed-group continuation` section was appended. That exact
prefix is retained in the current hypothesis file; the extension has its own
review in `GROUP_REVIEW.md`. The paired theorem and checker still match the
listed complete-file hashes. This does not extend the earlier source review
silently to the group checker or its subsequent experiment.

The checker source independently builds augmented rows and uses a direct
logical array across coherent store images, including mixed single/pair
request prefixes and explicit omitted-chord/early-seal controls. That is an
appropriate finite algebra check. It does not enumerate interleaved reader
loads, prove the parameterized theorem by testing, or implement a Rust paired
publication API. Any later execution receipt must retain those distinctions.
