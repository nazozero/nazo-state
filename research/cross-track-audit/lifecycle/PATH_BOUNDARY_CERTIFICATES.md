# Path repair, transient ghost labels and a sparse boundary certificate

**New cross-track result:** the tree-incidence construction in the encoding audit has a linear-time-in-path sequential repair, but an ordered repair has a constant-support *output residual*. This connects that construction to #17's pending publication witnesses and #19's lazy correction viewpoint. The positive algebraic property survives the concurrent counterexample; the concurrent algorithm remains open.

This is a derivation inside the current audit, not a claim of a historically new incidence identity. Tree incidence, XOR differences and boundaries are established mathematics. The candidate research opportunity is a provably correct, cheap *dynamic representation and publication protocol* using the property under arbitrary-key/native-value semantics.

## 1. Exact algebra and sequential operation

Let a tree have `n` labelled vertices and `n-1` edges. Work over `F_2^b`, so addition is XOR of `b`-bit words. Let `A` be the vertex-edge incidence matrix: each edge column has ones at its two endpoints. The decoded label vector is

`y = A c + a`,

where `a` is a fixed affine offset and `c` stores one word per edge. A tree gives full column rank `n-1`; the image is the zero-total-XOR subspace. The affine offset determines the fixed total XOR. If maximum degree is three, each label needs at most three cell reads/XORs, excluding key-to-row resolution and concurrency metadata.

For a desired exchange of two labels at vertices `s,t`, define `delta=y_s+y_t`. When `delta=0` the exchange is a no-op. Otherwise, let `P` be the unique `s`-to-`t` path. Setting `c := c + delta*1_P` changes the two endpoints by `delta` and leaves every other vertex unchanged, because each internal path vertex has two incident updated edges. This proves the final sequential transform, not intermediate visibility.

## 2. Any proper partial path creates an internal ghost

Let `F` be a nonempty proper subset of the edges of `P`, whose length is at least two. The intermediate labels differ from the old labels by

`r(F) = A(delta*1_F)`.

The support is the set of vertices incident to an odd number of selected path edges, namely the boundary `partial F`. If every internal vertex had even degree in `F`, its two adjacent path edges would have equal membership; induction along the path would force every edge to have the same membership. Then `F` would be empty or all of `P`, a contradiction. Therefore at least one **logically unchanged internal label** has a different intermediate value.

Consequently, for a multiword path repair, ordinary atomic cell stores plus immediate decoding are not even sufficient for a linearizable single-label read. This remains true with all memory operations sequentially consistent and with a reader obtaining a perfectly consistent snapshot of the intermediate cells. The problem is not a torn read; the intermediate representation itself decodes outside the operation's sequential specification.

The smallest example has three vertices, edge words `(1,3)` and labels `(1,2,3)`. Exchanging endpoints uses `delta=2`, with final edges `(3,1)` and labels `(3,2,1)`. After only the first edge store the labels are `(3,0,3)`. A query of the middle vertex can return `0`, although its label is `2` both before and after the logical swap. No legal linearization point explains that result.

This is an acceptance condition for the new construction, **not** a reason to discard its mathematical discovery. It also does not imply an RMW on every reader, a global lock, or a lower bound on every possible encoding.

## 3. Repair order controls the residual's size

Write `P=(v_0=s,v_1,...,v_L=t)`. If repair updates the first `p` consecutive edges from `s`, then

`A(delta*1_prefix(p)) = delta*(e_s + e_vp)`.

For `p=0` the two terms coincide and cancel; otherwise support size is exactly two. The proof is a telescoping XOR: each interior vertex occurs twice, leaving only the start and current frontier. Thus a path of arbitrary length has a constant-support residual at every **completed prefix boundary**.

For an arbitrary noncontiguous subset with `k` connected intervals, the boundary has exactly `2k` vertices. Alternating selected edges can have support proportional to the path length. The update order is therefore a real degree of freedom: it changes the size of the exact correction certificate even though the final update vector is the same.

## 4. A possible pending certificate, and its missing protocol

At a completed prefix state, a certificate `(s,v_p,delta)` describes the entire residual. To continue exposing the pre-swap labels while repairing, XOR `delta` only for the two boundary vertices. After the complete path is repaired, an atomic logical commit can switch from the corrected old interpretation to the final one.

The certificate uses `O(log n+b)` bits (a constant number of machine words when vertex identities and labels fit words). This is a **representation statement**, not a cost-free locator or a concurrent publication algorithm. A query must find applicable certificates, know which representation version they describe, and protect their lifetime. Multiple pending swaps can overlap; their residuals combine and their lookup/retention costs cannot be ignored.

### Edge-first and metadata-first both fail without a binding witness

Suppose a certificate says prefix length `p`, and the next edge moves the frontier from `v_p` to `v_(p+1)`.

- **Cell first:** change that edge, leave the old frontier momentarily. The old correction now leaves the false residual `delta*(e_vp+e_v(p+1))`.
- **Certificate first:** move the frontier, leave the old edge momentarily. The new correction introduces the same false residual.

In the three-vertex example, either first-half state decodes to `(3,0,3)` while the chosen exposed state is still `(1,2,3)`. A sequentially consistent reader can observe either interval. Merely storing the certificate before or after the edge does not solve the race.

This is precisely where #17's distinction between installed heap evidence and a captured-but-not-installed witness is useful. A correct invariant needs a **transition witness** covering both phases, not only endpoint equality. A possible research model records the next edge's old/new words plus a generation and a stable/pending phase; readers must obtain a self-consistent interpretation or validate/retry. Whether this can be localized without an expensive descriptor index is the unresolved question. The audit has not proved this suggested protocol.

## 5. Relation to the earlier tracks

| Earlier result | Concrete connection | What does not transfer automatically |
|---|---|---|
| #18 sparse insertion/repair and label-span restrictions | A tree-incidence repair is constrained by a small algebraic image; its path difference has a sparse boundary | Arbitrary key-to-row construction, absence verification and native payload ownership |
| #19 lazy correction at frozen `1b5bcdf` | An exact unresolved difference can be represented separately and charged later | Its component snapshot assumptions and unfinished numerical conclusions do not supply a concurrent protocol |
| #17 pending snapshot in dirty-inbox repair | The invariant is a disjunction of installed, dirty, or captured/pending evidence; path repair also needs a transition witness | Heap mutex/leaf lock ordering is not automatically valid for an encoding path |
| #2 SC snapshot and reservations | A correct final state plus SC memory does not legalize intermediate states; reservations or version-aware interpretation can exclude them | No theorem requires reader writes; ordinary seqlock validation needs atomic payload words or safe immutable versions |
| #5 conservative certificate repair | A numeric summary can omit a decisive transition even if endpoints look valid | A small residual does not remove publication, routing or reclamation information |

## 6. Independent finite checks

`check_path_boundary.py` does not import the encoding implementation. It directly enumerates all edge subsets for paths of lengths one through fourteen, computes vertex parity from incidence, checks the internal-ghost lemma for every nonempty proper subset, and checks the exact two-endpoint residual for every prefix. It also saves both publication-order counterexamples above and verifies the matching-prefix correction.

This checks **32,766 edge subsets**, including **32,738 nonempty proper subsets**, and **119 prefix states**. The two three-vertex counterexamples and every finite case count are in `path-boundary-checks.json`. The parameterized proofs above, not bounded tests, establish the arbitrary-length statements.

```sh
python research/cross-track-audit/lifecycle/check_path_boundary.py --out /tmp/path-boundary-checks.json
```

## 7. Next staged research task

**Mathematical milestone:** define the smallest query-visible state needed to bind a path prefix and its correction. Prove the invariant at every split step, including the descriptor-before-cell and cell-before-descriptor gaps, and arbitrary overlapping paths. Retain the three-vertex negative control.

**Construction milestone:** give a charged way for a query to discover only relevant pending corrections. Count cell words, descriptor words, mapping/index bits, descriptor lifetime, retries and writes. Compare a global-version control, per-edge reservation/version control and immutable-path publication before claiming a new advantage.

**Prototype milestone:** implement only the proven scoped scalar contract in Rust 1.100.0 / Edition 2024; use no racy non-atomic payload reads. Demonstrate small-history linearizability and meaningful forced-ABA/pause counterexamples. Keep arbitrary native borrowing, expiry, transactions and durability as separately stated gates for the eventual engine.

The early criterion is a new correct representation/protocol with a clear cost distinction; a first prototype need not beat a mature index to justify further study. Conversely, an algebraically constant-support residual is not yet a demonstrated constant-cost operation.
