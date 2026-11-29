# A dynamic sparse encoding with two-cell recoding

Issue #27. This is a new derived construction/cost theorem within the
repository, using the classical Whitney switch. It is not a new graph
isomorphism theorem, nor a worldwide priority claim for a coding technique.
The frozen pre-experiment hypothesis is `WHITNEY_PLAN.md`.

## 1. Two-terminal recoding theorem

Let a loopless graph have distinct terminals `u,v` and a set of internal
vertices `I` disjoint from them, whose only neighbors outside `I` lie in
`{u,v}`. Store the full vertex incidence
hints `y_w=XOR_{e incident w} x_e` for independent raw words. Switch the
attachment of every edge from `I` to `u` or `v`: replace its terminal by the
other terminal. Edges inside `I` and all other edges stay in place. Raw
identity and raw location do not change.

The orientation schedule is independent of the raw values: it may be fixed
in advance, driven by a public query/access pattern, or toggled as in the
prototype. The orientation field does not encode value-dependent side
information. Its inspection is still charged metadata work. This restriction
keeps the full independent raw-input domain valid when applying the parent's
fixed-encoding query lower bound. A value-dependent orientation selector
would need a different model and proof, even if its one bit were counted.

**Theorem W1.** After switching, the only hints needing modification are

\[
y'_u=y_u\oplus z,\qquad y'_v=y_v\oplus z,
\quad z=\bigoplus_{w\in I} y_w.
\tag{1}
\]

All other hints remain correct; every raw change still touches exactly two
hints. The recoding is an involution and preserves the complete information
rowspace of the hints.

**Proof.** Internal raw edges occur twice in the XOR defining `z`, so cancel.
The remaining terms are exactly the raw edges between `I` and the two
terminals. At each terminal, switching removes its previous side contribution
and adds the other contribution. Their XOR is `z`, giving (1). An internal
vertex keeps the same incident raw identities, so its hint does not change.
In particular `z` itself is unchanged by the switch. Applying (1) twice is
the identity. The row transformation is therefore invertible and preserves
the information rowspace. Each raw edge continues to have two endpoints. ∎

This gives a family of **dynamically changeable encodings**, not only changing
availability for a fixed encoding. The available information and therefore
the feasibility of every target/forbidden-set query remain identical. Its
cell-probe cost can change because the same information has a new sparse
basis/row presentation.

### Complete recoding cost

Computing `z` from (1) reads `|I|` existing hint cells. Applying the two XOR
assignments also reads the two old terminal hints and writes two hint cells:
the concrete operation has `|I|+2` hint reads and two hint writes.
Alternatively it can read the raw boundary of `I`, but only
when all those raws are available to the recoding operation; this option must
not read a query-forbidden raw. The hints-only route always respects raw
restrictions. That raw-boundary route still needs two old terminal-hint reads
and two hint writes. An already cached `z` would be extra value-dependent state and
would increase the update work on boundary raws; it is not assumed here.

For a topology supplied as a fixed side-membership description plus one
orientation bit, routing applies that bit to the two terminal names of side
edges. Thus switching changes one orientation field rather than physically
rewriting every column descriptor. That field is stored, read during routing,
and read-modify-written during a switch. The Rust prototype uses a one-byte `bool` for
this logical bit; it does not claim bit-packed physical storage. Explicit
per-edge endpoints without this indirection would have a different recoding
cost and are not interchangeable accounting models.

Only completed sequential states are covered. No claim is made that two hint
writes and a metadata write are an atomic publication to concurrent readers.

## 2. Explicit all-target family with an improved worst read bound

Choose integers `p>=1,r>=1`. There are terminals `u,v`, two hubs `a,b`, and
for each hub:

- a direct edge to each terminal;
- `p` degree-two page vertices, each joined to the hub and to `u`;
- `r` disjoint pairs of degree-two vertices, each forming a triangle with
  the hub.

There are

\[
n=4+2p+4r\quad\text{hints},\qquad m=4p+4+6r\quad\text{raws}.
\]

Switch the entire `b` side, consisting of `b`, its pages and its triangle
vertices. Its page paths now join `b` to `v`; all direct terminal/hub edges
remain present but their raw labels are switched appropriately. Store the
same `n` hints before and after. Every raw update changes two hints in either
orientation. The switch reads `1+p+2r` interior hints plus two terminal hints,
writes two hints and read-modify-writes one orientation field. The alternate
raw-boundary route has `p+2` raw reads plus two terminal-hint reads,
subject to the availability condition above.

**Theorem W2.** For every target raw, with that target forbidden and all other
raws allowed, the exact worst deterministic-adaptive query costs are

\[
R_{\rm before}=p+2+\min(p,2r),\qquad
R_{\rm after}=p+2.
\tag{2}
\]

These count hint/raw data-cell probes. Orientation-field accesses and routing
work are separately charged as above; they are not silently included in (2).

Thus the worst read bound strictly improves while the raw count, hint count,
information content and per-raw update support all stay the same. Taking
`r>=p/2` gives `2p+2` versus `p+2`; the ratio tends to two. This comparison is
between the two explicit encodings, not a lower bound on all possible codes
with these parameters.

**Upper bounds for all targets.** Before switching, only edges `ua,ub` can
need more than two reads: every other edge has a degree-two endpoint. For
`ua` use the cheaper endpoint hint, of degree `2p+2` or `p+2+2r`. These
degrees give the first bound in (2). After switching, both terminals have
degree `p+2`; any direct terminal/hub edge can be read from its terminal
hint and its other incident raw cells. Every remaining edge has a degree-two
endpoint. This proves the bound for **every raw target**, not one example.

**Exact lower bound at `ua`.** Apply the parent's optimal-support theorem.
For fixed core potentials `q_u,q_v,q_a,q_b`, eliminate each degree-two page
or triangle pair optimally. A page connecting potentials `s,t` contributes

\[
\min_{z\in\{0,1\}}\{z+[z\ne s]+[z\ne t]\}=s\lor t.
\]

A triangle pair based at potential `s` contributes `2s`. Let `t=q_u`
before the switch and `t=q_v` after. The resulting complete support cost is

\[
\begin{split}
q_u+q_v+q_a+q_b
&+p(q_u\lor q_a)+p(t\lor q_b)+2r(q_a+q_b)\\
&+[q_u\ne q_a]+[q_v\ne q_a]
 +[q_u\ne q_b]+[q_v\ne q_b]-1.
\end{split}
\tag{3}
\]

The target requires `q_u!=q_a`. The `−1` removes exactly its raw cell.
Minimizing the other two core bits in (3) gives:

| Target orientation `(q_u,q_a)` | Before | After |
|---|---:|---:|
| `(1,0)` | `2p+2` | `p+2` |
| `(0,1)` | `p+2r+2` | `p+2r+2` |

These minima occur at `q_v=q_b=0`; direct substitution of the other three
possibilities only adds nonnegative terms for `p,r>=1`. Taking the smaller
row proves exactness of (2). The inherited independent-input argument extends
the support lower bound to exact deterministic adaptive decoding. ∎

## 3. What improves and what does not

The improvement concerns the **maximum over the complete declared query
family** with no additional forbidden raw. Some previously cheap queries
become more expensive. For the checked examples `p=1,r=1` and `p=2,r=1`, the
sum of all single-query optima stays the same; no average-read improvement
is claimed for that profile.

If a switch is done on demand, charge the entire `|I|+2` hint read cost, the
two hint writes, and the orientation access/write before comparing against
the old query. This is not a free adaptive query decoder. Reuse across many
future queries or a justified workload change is needed to amortize recoding.

The family contains triangles and is not 3-connected. This is compatible
with the rigidity boundary in `COMPONENT_COSTS.md`: separator freedom is
exactly an available direction outside that restricted obstruction.

Availability of one additional raw is a **separately checked finite profile**,
not part of the parameterized improvement theorem. The worst costs in that
profile remain five and six respectively for the two finite examples:

| `(p,r)` | `n,m` | Extra forbidden | Before worst | After worst | Before sum | After sum |
|---|---|---:|---:|---:|---:|---:|
| `(1,1)` | `10,14` | `0` | `4` | `3` | `32` | `32` |
| `(1,1)` | `10,14` | `1` | `5` | `5` | `442` | `438` |
| `(2,1)` | `12,18` | `0` | `6` | `4` | `44` | `44` |
| `(2,1)` | `12,18` | `1` | `6` | `6` | `792` | `788` |

The singleton-forbidden sums cover every target and every distinct forbidden
raw; they are descriptive finite statistics, not measured engine performance.

## 4. Executable evidence and costs of the prototype

`verify_whitney_switch.py` generates the two finite families, compares all
`1,040` target/availability instances by complete q enumeration and the
unchanged inherited Rust minimum-cut evaluator, and expands every returned
identity on every raw coordinate. It additionally checks `32` complete raw
basis recodings and `552` update/recoding commutations. Each representative
certificate retains both full encoding columns, contracted components, costs,
q/cut and actual raw support. The input batch is regenerated, not committed.

`whitney_switch.rs` is the separate sequential scalar construction in Rust
1.100.0 / Edition 2024, with no dependencies and no unsafe code. It reuses the
raw array and fixed edge descriptions, borrows the relevant hint slice during
switching, and performs ordinary raw overwrites by XOR delta. All queries are
checked at every completed update/switch state for 32 generated parameter
pairs. Its invariant oracle recomputes the entire encoding and is test-only.
The read helper also scans edge descriptors; its work is explicitly not
identified with the data-cell count. This is a correctness prototype, not an
optimized locator or a timing benchmark.

```sh
rustc +1.100.0 --edition=2024 -D warnings -C opt-level=2 \
  research/sparse-retrieval/graph/whitney_switch.rs -o /tmp/graph27-switch
/tmp/graph27-switch
python3 research/sparse-retrieval/graph/verify_whitney_switch.py \
  --binary /tmp/graph27-decoder --output /tmp/whitney-switch-replay.json
```

Root review caught an initial accounting error: the first draft counted only
the reads that form `z`, omitting the two old terminal values read by `^=`.
The theorem about two changed hint cells was unaffected. The implementation
receipt now reports interior, terminal and total hint reads separately. The
frozen plan retains this correction rather than silently erasing the error.

The `/tmp/graph27-decoder` build is in `COMPONENT_COSTS.md`. No original
researcher's active search is invoked. No assertion about arbitrary native
owned values, concurrent publishing, TTL, durability or engine speed follows
from this scalar construction.

## 5. Provenance and novelty limits

The graph operation is the classical Whitney switch, described in §1 of
Fomin–Golovach, *Kernelization of Whitney Switches*, ESA 2020
([primary paper](https://drops.dagstuhl.de/storage/00lipics/lipics-vol173-esa2020/LIPIcs.ESA.2020.48/LIPIcs.ESA.2020.48.pdf)),
which credits Whitney and earlier work. We derive its charged two-hint
recoding equation and the explicit all-target cost family above. Finding an
exact prior statement of this storage specialization remains a literature
question. Its identity with well-known graph operations is disclosed rather
than hidden by a new name.
