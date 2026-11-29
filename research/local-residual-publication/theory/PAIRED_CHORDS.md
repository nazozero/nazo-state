# Fixed leaf chords: paying representation redundancy for a larger local commit

Issue #25. This note is a mathematical extension of `LOCAL_SEAL.md`; it
does not modify or claim execution of the existing replacement-only Rust
type. All topology and pair assignments below are fixed before use.

**Result.** One additional coded cell between two visible leaves lets the
same local-seal grammar atomically publish changes to both leaves. A
fundamental-cycle kernel transformation changes the physical update
support while preserving its logical residual. For a fixed graph with one
chord, the resulting support bound is optimal within the stated
nonzero-final-chord family. This is paid redundancy in an encoding family,
not a general transaction engine or a claimed speedup over ordinary packed
atomic pairs.

## 1. The fixed augmented representation

Let T be the fixed rooted degree-at-most-three tree, with hidden root h=0
and visible vertices Q. Tree edges use the incidence decoder from the
parent construction. Choose two distinct visible leaves u,v and add one
fixed chord cell f with decoder column

```
b_f = e_u + e_v.
A   = [B | b_f].
```

Initially the chord symbol is zero, so existing values have the same
encoding. It nevertheless belongs to both endpoint query footprints from
the start. Subsequent queries include it whether its current value is
zero or nonzero.

Each coded cell remains an actual atomic tuple
`(base,delta,generation,seal)`. There is one serialized writer, one common
fresh generation domain across tree and chord cells, no generation wrap,
no cleanup/abort, and at most one write to a cell in an operation. The last
installed cell has seal one; all earlier cells in that generation have
seal zero. The usual base absorption folds the previous committed delta
before placing a new term.

Each paired leaf's coded-symbol degree rises from one to two. Other tree
vertices keep degree at most three. For several pairs, use a fixed matching
of visible leaves: each leaf belongs to at most one chord. Then every row
still uses at most three coded symbols, but there is one extra atomic data
word per pair and a charged way to find the chord from its leaf ID.

The graph is no longer a tree. The tree remains a basis of the zero-total-
XOR subspace, while each chord adds a redundant kernel direction. No
minimum-rank `n-1`-cell storage claim is retained after adding these words.

## 2. The kernel freedom, explicitly

Let `P_u` and `P_v` be the binary root-to-leaf path vectors, padded with
zero at the chord coordinate. Their XOR is the unique u-to-v tree path.
Let f also denote the unit vector of the chord coordinate. Then

```
k_f = P_u + P_v + f,
A k_f = (e_h+e_u) + (e_h+e_v) + (e_u+e_v) = 0.
```

This is the classical fundamental-cycle identity. Its use here is to
select a representation change with a useful **final-cell observation
support**, not to claim a new cycle-space theorem.

For desired visible increments `delta_u,delta_v`, the canonical tree
increment is

```
q_0 = delta_u P_u + delta_v P_v.
```

For any scalar XOR word epsilon, adding a kernel vector gives

```
q_epsilon = q_0 + epsilon k_f
          = epsilon f
            + (delta_u+epsilon) P_u
            + (delta_v+epsilon) P_v.
```

Every member has exactly the same logical residual:

```
A q_epsilon = delta_u e_u + delta_v e_v
              + (delta_u+delta_v) e_h.
```

The hidden-root term balances the total XOR. It is not an extra native
handle, a visible transaction participant, or a value that may be queried
with the visible local decoder.

For a graph with exactly this one chord, these are **all** increments with
the desired residual. Indeed, a kernel vector with chord coefficient
epsilon must have tree part epsilon times the u-to-v path, by injectivity
of the tree incidence columns. Thus the kernel has one free scalar-word
parameter. With several chords there are several independent parameters;
the one-parameter support optimum below must not be promoted to an
unproved optimum over all of them.

## 3. Preparing a paired update

The writer obtains the two current committed scalar values and the
prepared target values, then computes their XOR increments. It normalizes
the request before reserving or installing a generation:

| Increment case | Operation |
|---|---|
| Both zero | No-op; no stores and no modifying generation |
| Exactly one nonzero | Ordinary hidden-root replacement at that endpoint; its target-adjacent tree edge is sealed last; chord unchanged |
| Both nonzero and equal | One sealed chord installation with that common delta |
| Both nonzero and unequal | The kernel choice described below; tree path first, chord last |

For the last case put `Delta=delta_u+delta_v`. Choose epsilon=delta_u to
remove the u branch:

```
q = Delta P_v + delta_u f.
```

Install Delta on every tree edge from h to v, all unsealed, then install
the chord with delta_u and seal one. Symmetrically, epsilon=delta_v uses
`Delta P_u` and a chord increment delta_v. Choose the shallower remaining
endpoint path when minimizing nonzero coded-cell stores.

If the two nonzero increments are equal, Delta is zero and no tree edge
is installed. The sealed chord store alone changes the two endpoints.
An actual swap of unequal endpoint labels is this case, with
`delta_u=delta_v=x_u XOR x_v`. Ordinary prepared pair assignments are
broader than swaps; native identity is preserved only to the extent the
prepared target handles actually preserve the intended identities.

Unlike the one-visible-target routine, the tree edge next to the remaining
endpoint is **not** the committing cell here. It is installed unsealed
with the other tree edges. The chord is always the final sealed cell when
both increments are nonzero.

## 4. Why all visible points still decode locally

The relevant general support condition is

```
supp(Aq) intersect Q subseteq supp(A_final_cell).
```

Here the nonzero visible residual is contained in `{u,v}`, exactly the
chord's observation support. Consider a coherent full row at an arbitrary
visible point w, with maximal generation G, maximal residual rho, and the
OR of seals only at that same generation.

All smaller observed generations committed before G began. If a local
maximum-generation seal exists, G committed. If rho is zero, its phase is
irrelevant. Suppose rho is nonzero, no same-generation seal is present,
but G had nevertheless committed. Every nonzero cell of its increment
was then installed. None of its cells incident to w can have been
overwritten later, because such a replacement would have a larger local
generation, contradicting maximality of G. Consequently rho equals the
entire logical residual of that operation at w.

That nonzero visible residual implies w observes the final cell by the
support condition. Its still-current same-generation sealed word must
therefore be present, a contradiction. Hence nonzero unsealed maximal
residual means pending, just as in the single-target construction.

This argument is about fixed decoder rows and completed increment support,
not about acyclicity of the column graph or uniformity of all increments.
It therefore applies to the tree plus chord, including the unequal tree
and chord deltas above.

### Alternating ordinary and paired operations

Every normalized operation satisfies that same support condition: an
ordinary single replacement is covered by its final target-adjacent tree
edge, and a paired replacement by its chord. Fresh generations and the
no-cleanup/no-abort rule preserve the seal of a completed operation until
that cell is overwritten with a later generation. Such an overwrite is
itself observable as a larger local maximum at every row that sees the
cell.

Thus a stale smaller-generation seal cannot certify a newer pending
operation, and a missing old seal cannot leave a partially surviving old
operation falsely treated as the local maximum. The same lemma applies
inductively to arbitrary admitted single/pair alternation. There is no
requirement that the previous operation used the same path, the same pair,
or the same scalar delta.

Full-word double collection then gives the usual common frozen interval.
The pure local decoder is correct throughout that interval, so a successful
read is linearizable without a separate phase or anchor lookup. A reader
may pause across several repairs before tag exhaustion; changed incident
words force retry. Fixed topology and complete chord discovery are part
of this proof, not consequences of edge validation.

## 5. Exact support cost in the single-chord family

Let the LCA of u,v have depth d, and let its two leaf branches have lengths
a,b respectively. Thus

```
depth(u)=d+a,    depth(v)=d+b,    a,b>=1.
```

The shared root-to-LCA prefix has coefficient
`delta_u+delta_v`, independent of epsilon. The two exclusive branches have
coefficients `delta_u+epsilon` and `delta_v+epsilon`. For a nonzero epsilon
and a nonzero final chord installation, the exact support size is

```
|supp(q_epsilon)| = 1
  + d [delta_u != delta_v]
  + a [epsilon != delta_u]
  + b [epsilon != delta_v].
```

When the two deltas are nonzero and unequal:

- epsilon=delta_u gives `1+d+b = 1+depth(v)`.
- epsilon=delta_v gives `1+d+a = 1+depth(u)`.
- Any other nonzero epsilon leaves both exclusive branches nonzero,
  giving `1+d+a+b`, strictly larger than the smaller preceding choice.

When both deltas equal a nonzero delta, choosing that epsilon leaves only
the chord, with support one. Other nonzero choices retain both branches.

Therefore the minimum is

```
1 + [delta_u != delta_v] * min(depth(u),depth(v)),
```

for the **both-nonzero** cases, in a graph with this single chord and with
the chord required to be the nonzero final sealed cell. Since every
required changed cell is actually installed once, this is also the
minimum number of these coded-cell stores in that representation family.

The scope matters. The zero-delta cases were normalized separately. A
direct single replacement is a correct choice for an exactly-one-zero
case, but no unrestricted optimality for that case is claimed here. With
other chords available, extra kernel directions may change support
minimization. More radical layouts, packed direct values, additional
metadata and different phase grammars are outside this restricted optimum.

## 6. Complete costs and the packing comparison

| Item | Charged consequence |
|---|---|
| Coded storage | One extra 64-bit atomic cell per fixed pair, beyond the tree cells |
| Query footprint | Paired leaves have two coded cells; other vertices retain at most three |
| Concurrent query | Twice the coded footprint for the current uniform reader; mapping/address work and retries remain additional |
| Pair publication | One chord store if equal nonzero deltas; otherwise one tree path plus the final chord store |
| Endpoint preparation | Obtain exact current endpoint values and compute the prepared deltas |
| Choosing the shallower path | Depth information must be precomputed and stored, derived arithmetically, or found by a charged parent walk |
| Routing | Fixed pair-to-chord and vertex-to-chord discovery; arbitrary matching metadata is not free |
| Temporary path state | A parent walk can install the chosen path with constant route state; no full path buffer is mathematically required |
| Lifetime and horizon | Existing scalar no-wrap, stable-cell, single-writer and native-borrow boundaries remain |

The at-most-three figure counts coded symbols. An immutable partner table
or chord-index directory can add its own memory access; it must not be
silently omitted when reporting total reads. A specially chosen arithmetic
matching can have a different routing cost, but needs its own explicit
construction.

Two toy 16-bit values also fit in one ordinary packed atomic word. That
direct representation can already atomically publish an arbitrary prepared
pair, without this tree or the additional path stores. Accordingly, the
present result proves neither a hardware advantage nor a universal new
multiword-transaction capability. Its concrete mathematical content is
that paid representation redundancy adds a kernel degree of freedom which
can alter update support and satisfy the local-seal observation condition
inside this existing encoding family.

## 7. Scope and discriminating controls

- **Fixed pair, not arbitrary pair.** A target pair without the preassigned
  chord does not acquire this commit cell for free. Installing chords at
  runtime would change row discovery and needs the layout proof discussed
  in `DYNAMIC_APPEND.md`.
- **Fixed matching, not an uncharged complete graph.** One chord for every
  possible pair would grow storage and query degree. The leaf-matching
  bound only applies when each leaf belongs to at most one chord.
- **Marker location matters.** Sealing a tree edge instead of the chord in
  a both-nonzero pair update can leave the other changed visible endpoint
  without the final marker and violates the support condition.
- **No free repeated write.** Combine the prepared increment first. A
  cell cannot be installed twice under one generation using this proof.
- **No stale unaugmented footprint.** A zero initial chord does not justify
  omitting it forever. After a chord-only swap, such a reader would still
  see unchanged tree cells and return a stale value.
- **Logical preparation is distinct from publication.** A prepared pair
  assignment is not a proof of FnOnce staging, native object retention,
  arbitrary multiwriter conflict handling, exact TTL or durable commit.

## 8. Evidence stage and next finite check

The parameterized proofs above establish a model-level construction. No
Rust chord type, broad experiment or hardware timing was written or run
for this note. The next small independent check should build its own
augmented incidence rows, mix ordinary single updates and paired nonzero
increments, verify every split store against a direct logical array, and
retain equal/different-delta and wrong-final-marker controls. It should
inspect older generations surviving later operations, not just an isolated
first pair update.

The phase-support and fundamental-cycle arguments are explicitly separated:
classical linear algebra supplies the kernel; the representation/protocol
claim is how a chosen kernel shift changes the observable final-cell
condition and the exact charged update support. No worldwide-priority
claim follows from this combination alone.
