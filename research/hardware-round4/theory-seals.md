# From word support to physical-line support in local publication

Date: 2026-11-29. Mathematical construction and finite Rust evidence. No measured
cache-coherence or engine-speedup theorem is asserted.

## Fixed inputs and the question

Issue [#25](https://github.com/nazozero/nazo-state/issues/25), fixed checkpoint
`35379f847c97405391c0cd38ada2b287a19476a8`, proves a local-seal representation and a
fixed leaf-group extension. The exact sources are
[LOCAL_SEAL.md](https://github.com/nazozero/nazo-state/blob/35379f847c97405391c0cd38ada2b287a19476a8/research/local-residual-publication/theory/LOCAL_SEAL.md)
and
[FIXED_GROUP_CELL.md](https://github.com/nazozero/nazo-state/blob/35379f847c97405391c0cd38ada2b287a19476a8/research/local-residual-publication/theory/FIXED_GROUP_CELL.md).
The fixed group adds a redundant cell f to a tree incidence representation.
For a prepared logical update r, its complete one-parameter increment family is

    q(epsilon) = (q0 XOR epsilon*p, epsilon), epsilon != 0,

where p_e is binary, Bq0=r, Bp=b_G, and f is installed last with a seal. Cells
whose increment is zero are not written. The logical update is independent of
epsilon. The original exact optimum minimizes the number of written cells:

    W(epsilon) = 1 + F + |S| - freq(epsilon),
    S = {e: p_e=1}, F = |{e: p_e=0 and q0_e!=0}|.

The old nonzero mode is correct for that objective. The new question is whether
the same algebraic freedom has a different optimum after physical placement is
made part of the model. This is an extension of the prior construction, not a
claim that weighted histograms, kernels or cache locality are new concepts.

## 1. Exact written-line theorem

Fix a placement map line(e) and a line for f. The line size and placement must be
specified. In our Rust construction these are observed addresses divided by a
**modeled** 64 bytes. This is not a measurement of the physical CPU coherence size.
Every written cell is a whole atomic word; the seal word is always written.

For a line l, split its tree cells into S_l={e in l:p_e=1} and T_l={e in l:p_e=0}.
A line outside f's line has no written cell exactly when:

1. q0_e=0 for every e in T_l; and
2. q0_e=epsilon for every e in S_l.

This equivalence is immediate by expanding each component of q(epsilon). It also
handles lines with no odd-cut cells: these are either always quiet or forced by
a nonzero fixed component. The seal line is forced regardless of tree cells.

Classify every line with potential support into:

- Forced: seal line, a nonzero fixed component, or two unequal q0 values on S_l.
- Zero-homogeneous: nonempty S_l, all those values zero, no fixed obstruction.
  It is also always written because epsilon=0 is not admitted.
- Cancellable at t: nonempty S_l, all those values equal a nonzero t, no fixed
  obstruction, and no seal. It is written exactly when epsilon!=t.
- Irrelevant: no S_l and every fixed component zero; never written.

Let beta_l>=0 be weights fixed independently of epsilon during this decision.
Let H(t) be the total beta weight of the cancellable-at-t lines and K the total
weight of all potentially written lines. Then the exact support objective is

    L_beta(epsilon) = K - H(epsilon).

The weights can represent a declared line budget or a calibrated conditional
model. An algorithm cannot assume free access to a CPU's current sharer state.
Obtaining and maintaining adaptive weights is additional work. Our prototype
uses fixed integer weights only.

### Composite exact optimum

For alpha>=0 and the declared cost

    C(epsilon) = alpha*W(epsilon) + L_beta(epsilon),

all epsilon-independent terms can be removed. A minimizer is exactly a nonzero
epsilon maximizing

    alpha*freq(epsilon) + H(epsilon).

The proof remains valid when the seal shares a line with odd-cut cells: that
line contributes no cancellation reward. It remains valid for nonuniform beta,
zeros among q0, fixed nonzero components and heterogeneous lines. If every
reward is zero, any nonzero epsilon is optimal. For a nonzero group request,
at least one odd-cut leaf has nonzero q0, so with alpha>0 an optimum occurs among
observed nonzero odd-cut values.

This minimizes the displayed objective, **not elapsed cycles**. It does not count
ownership transfers, cache misses, writebacks, pipeline stalls or coherence
messages. Repeated stores to one line may have different costs from one store;
one previously shared line may be more expensive than several privately owned
lines. These are calibration questions and can falsify a chosen cost model.

## 2. A realizable counterexample to the old objective

Use the original arithmetic tree with visible vertices 1..9, hidden root 0,
and leaf group G={4,5,6,7,8,9}. Vertices 1,2,3 each parent two group leaves.
Give the six leaves deltas [a,a,a,a,b,b], a!=b, a,b!=0. Therefore

    q0 = [0,0,0,a,a,a,a,b,b]
    p  = [0,0,0,1,1,1,1,1,1].

Place edges 0..6 in one line, edge 7 in a second, edge 8 in a third, and f
in a fourth. The Rust prototype uses aligned 64-byte blocks and verifies the
actual address classes. No hypothetical arbitrary q0 outside the tree model
is needed for this witness.

| Choice | Installed atomic words | Written lines | alpha=1, beta=3 model cost |
|---|---:|---:|---:|
| epsilon=a, old word mode | 3 | 3 | 12 |
| epsilon=b | 5 | 2 | 11 |

Thus minimizing writes is not equivalent to minimizing written lines. The
second policy is favored by this composite model iff beta>2*alpha. Its extra
SC stores and selection work can still make it slower on real hardware. That
would reject these weight values for that regime, not invalidate the support
theorem or the original publication proof.

## 3. Sufficient line information and a next representation problem

The cancellation classification needs only a small summary for each line:
whether any fixed component is nonzero; whether odd-cut cells are absent,
homogeneous at t, or heterogeneous; and whether the line contains f. These
summaries combine associatively: absence is the identity, equal homogeneous
labels stay homogeneous, unequal labels become heterogeneous, and the forced
flag combines by OR. This is a sufficient statistic for the line reward.

Consequently a later implementation can accumulate these summaries while it
already prepares q0, instead of rescanning all cells by physical line. It must
still charge summary storage, address discovery, clearing/updating summaries,
and the weighted-histogram maximum. The current smallest implementation performs
the explicit extra pass, using preallocated scratch plus sort_unstable. It has
O(m log m) selection work and O(m) scratch for m tree cells, following O(m log m)
one-time line grouping. There is no constant-time mode oracle.

For a general one-dimensional field kernel q=q0+epsilon*k, every k_e!=0 cell
has one cancellation parameter -q0_e/k_e. A line cancels when all of its
nonconstant cells agree on that parameter and its constant cells are zero.
The same theorem follows after this relabeling. Division and field arithmetic
are additional costs; the implemented XOR family only uses binary p.

For d independent kernel parameters, a line's cancellation set becomes the
affine solution set K_l*epsilon=-q0_l. The physical objective asks for a parameter
belonging to maximum total weight of these affine sets, subject to the final
publication-cell constraints. A collection of per-cell modes no longer solves
this problem. This connects to the earlier residual-quotient/affine-fiber work,
but requires a new search/representation theorem before any cheap dynamic
algorithm is claimed. The graphic decoder's original cell min-cut result cannot
simply be reused for this union-of-lines cost.

## 4. Executed evidence and code

`harness/src/seals/gauge.rs` implements both the old word-mode and the new exact
weighted policy. Its direct support calculator is separate from selection.
The accepted Rust unit test exhausts 84,240 objective instances: n=1..4, every
binary p, every two-bit q0 vector, three placements, two seal placements and
three alpha choices with nonuniform beta. For every instance all three nonzero
epsilon supports are enumerated independently with a BTreeSet of lines; selected
cost must equal the minimum. It also checks the original word optimum.

An independent researcher checked all set partitions including f's placement:
205,746 parameter instances and 617,238 epsilon comparisons, recorded in
`evidence/block-observability.json` and `verify_block_observability.py`.
These are distinct finite spaces; their counts are not merged into a priority
or exhaustive-general-correctness claim.

`harness/src/seals/group.rs` implements the fixed nine-row/six-leaf family with
SC atomic words, generation31 and no wrap. Each policy traverses every nonzero
two-bit six-leaf request (4095) in a continuous sequence. After **every separate
store**, every visible row is compared with a direct array: old before f's store,
new after it. This is 8190 requests across two policy runs. Old committed terms
persist and are folded by subsequent writes. The test is coherent split-state
evidence, not a new exhaustive interleaved-reader history search.

The read code uses complete fixed rows and SC double collection; its correctness
argument inherits #25's no-repeat common-interval theorem. No weaker memory
ordering is introduced. The standalone code is not an exposed multiwriter API,
and no group reclamation, crash recovery or infinite generation reuse is claimed.

The benchmark includes correction preparation and parameter selection in its
timed update. It replays the deterministic inputs after timing to compute the
exact written-line support, and checks that replayed store counts match the
actual source-store count. That replay is labelled in the emitted metric and is
not a hardware traffic observation. Setup allocations are outside the update;
the separate allocator census records executed hot-loop allocation calls.

## 5. What hardware outcomes must change next

1. If line-aware selection reduces written-line support but increases time,
   separate preparation, SC-store count and footprint effects through isolated
   kernels/counters. The theorem never promised that beta=3 is calibrated.
2. If group f dominates shared-line traffic, parameter selection cannot remove
   it: the local-seal coverage condition requires every changed row to observe
   the committing cell. Changing that common footprint requires a new publication
   grammar or a different representation, not a different histogram weight.
3. If unchanged parent rows retry under descendant updates, ask whether validation
   can certify the *observable* state with less information than whole-word
   equality. Equal decoded values alone are not established sufficient; retain
   #25's torn-collection negative controls before proposing a weaker validator.
4. If scalar reads are dominated by six loads/summary computation, note that
   #25 already proves a one-load leaf specialization. The current uniform reader's
   second leaf load is an implementation cost, not a proven lower bound.
5. If fixed-owner planes interfere despite word-disjointness, refine their
   independence relation by physical cache lines and query sharer sets. Paid
   padding or alternative placement can trade cache/TLB footprint against
   sharing; the separate atomic slots alone prove only logical nonoverwriting.

All five questions preserve the original semantic contract. They turn observed
costs into representation or proof obligations while leaving immature positive
constructions available for further research.
