# Review: exact completion with raw overwrites and an invariant summary

Date: 2026-11-29, Asia/Shanghai. This is an independent derivation of the
fixed-support completion criterion proposed during root/theory collaboration.
The blind-overwrite correction and summary-repair condition were identified
and checked in parallel. This is a mathematical review; no kernel-checked
formal proof or executed finite certificate is asserted by this file.

## 1. Precise model

Work over an arbitrary field. Let

    x=r+Up,    s=Cr,

where `r in F^n` and `p in F^k` may be arbitrary, while public `U,C` are
fixed. A logical bulk operation is `x'=(I+L)x`. The implementation may read
all of `p,s` and the old raw coordinates in a fixed set `I`. It overwrites
exactly a fixed set `J` of raw cells by values computed from those readings,
leaves other raw cells unchanged, changes `p`, and repairs the summary
invariant `s'=Cr'`. There is no other value-dependent state. Descriptor and
summary reads/writes are charged separately; they are not raw source probes.

Let `E_J` embed the selected coordinates, `P_J=E_J E_J^T`, and put

    O = [C; E_I^T],       W = [U, E_J],       A = L+P_J.

**Reviewed theorem.** Such an exact deterministic algorithm exists if and
only if all three conditions hold:

    col(L)       subset col(W),                    (C1)
    row(L+P_J)   subset row(O),                    (C2)
    row(C P_J)   subset row(O).                    (C3)

The computation may be nonlinear and adaptive inside the already supplied
set `I`; the theorem does not require its arithmetic to be linear.

## 2. Necessity, independently checked

Set `p=0`. For every `r`, the displacement satisfies

    Lr = U(p'-p) + E_J(r'_J-r_J).

It lies in `col(W)`, proving (C1).

For (C2), compare `r=0` and an arbitrary `h in ker(O)` at the same `p=0`.
The algorithm receives the same `s`, all the same permitted raw answers,
and the same descriptor. It therefore computes the same new descriptor and
the same assigned raw values. The two final logical states differ by
`(I-P_J)h`, because only the unassigned old residual coordinates carry the
hidden difference. Correctness says they differ by `(I+L)h`. Subtraction
gives `(L+P_J)h=0`; equivalently (C2).

The final summaries are likewise identical on those two runs, whereas the
invariant says their difference is `C(I-P_J)h`. Since `Ch=0`, this is
`-CP_Jh`; hence (C3). This last step is essential: erased source information
can still be needed to repair a retained summary.

## 3. Sufficiency, with an explicit implementation

As `col(P_J) subset col(W)`, (C1) implies `col(A) subset col(W)`. Together
with (C2), this gives a matrix `K` satisfying `A=WKO`. There is also `T`
with `LU=WT`, by (C1). Finally (C3) supplies `Q` with `CP_J=QO`.

Read `y=Or=(s,r_I)`. Compute the block vector

    [b; a] = Ky+Tp.

Assign `p'=p+b`, assign `r'_J=a`, leave other raw residual cells unchanged,
and set

    s' = s-Qy+C E_J a.

Then

    x' = x-P_Jr+W[b;a]
       = x-P_Jr+(L+P_J)r+LUp
       = (I+L)x,

and `s'=C(r-P_Jr+E_Ja)=Cr'`. Every quantity in the construction is known
from the allowed observations. Factor discovery and all dense arithmetic
remain charged preprocessing/execution; the theorem is about feasibility
and source access, not a free fast planner.

## 4. Exact new-source cost for a fixed feasible write set

For a fixed `J` satisfying (C1), define the stacked target

    D_J = [L+P_J; C P_J].

The optimum weighted sum of raw-coordinate probe costs is exactly

    min_I sum_(i in I) w_i
    subject to row(D_J) subset row(C)+span{e_i^T : i in I},

for fixed nonnegative weights. Necessity is (C2)-(C3), and sufficiency is
the construction above. Thus source traffic simultaneously accounts for
logical action completion, unread erasure and future summary repair. The
number of written raw cells, descriptor work, cache reads/writes and planner
cost are distinct quantities.

If `J` is an allowed superset rather than the exact assigned set, minimize
over actual subsets `J' subset J` as well. Blindly treating every permitted
cell as overwritten can impose false additional constraints.

## 5. Three counterexamples that must remain with the theorem

### The uncorrected row-space condition is false

Take no descriptor or cache, `I` empty, `J={j}`, and `L=-P_J`. Zeroing raw
coordinate `j` is a legal blind assignment with no raw read. Yet `row(L)`
is not contained in the empty observation space. The correct target is
`L+P_J=0`: overwriting can erase information without first learning it.

### Logical feasibility does not imply cache repair

Take `n=2`, no descriptor, `C=(1,1)`, no raw reads, `J={1}`, and
`L=-P_J`. Raw state can become `(0,r_2)` by assignment. The new cached
sum would be `r_2`, which cannot be recovered from `r_1+r_2` alone.
Conditions (C1)-(C2) hold, but (C3) fails. States `(0,0)` and `(t,-t)`
are indistinguishable before the overwrite and require different repaired
summaries when `t != 0`.

### Fixed-support iff is not an adaptive-write theorem

Over GF(2), the two-dimensional even-parity subspace of `F_2^3` has three
nonzero vectors, each of support two, but the union of its supports has
size three. A writer that knows the desired displacement can choose its
two changed coordinates separately for each input. No fixed two-coordinate
set contains the complete image. Therefore a zero-input execution's write
set cannot support the global image claim (C1) for arbitrary adaptive
writers.

For an adaptive algorithm, the zero execution still yields the two
transcript-local row conditions for its actual observed set `I_0` and
overwritten set `J_0`. All hidden vectors in `ker([C;E_I0^T])` produce the
same transcript, assigned values and descriptor. The global fixed-support
column condition needs its stated fixed-support premise. No full adaptive
completion iff is claimed.

If conventional raw read-modify-write is required, every changed raw cell
is also an input probe, so `J subset I`. Then (C3) is automatic, and (C2)
reduces to `row(L) subset row(O)` because `row(P_J) subset row(O)`.
This recovers the simpler increment model while accurately charging its
implicit old-value reads.

## 6. Scope and originality assessment

The elementary row-space indistinguishability lemma is inherited from C19
and is related to established systematic linear data structures. The
potential contribution here is its joint application to additive descriptor
correction, physical assignment stores, and mandatory future-cache repair,
with an exact optimum for each fixed raw write set. This is not a global
lower bound for unrestricted adaptive state engines or a literature-priority
certificate.

For a physical-block version, source probes and write sets must be replaced
by complete charged block-coordinate subspaces. Counting one arbitrary
linear functional as one cache-line read would change the model and is
not justified by this theorem.
