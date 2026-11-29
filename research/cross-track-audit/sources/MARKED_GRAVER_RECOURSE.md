# A marked-request corollary for bounded block recourse

Date: 2026-11-29 UTC. Status: proved conditional mathematical corollary,
with an independently checked finite example. This is an application of
classical Graver decomposition and N-fold stabilization, not a claim of a
new Graver theorem or a storage-engine breakthrough.

## 1. Why same-fiber connectivity was not enough

The previous note connected layouts with the same additive constraints.
A real insert/delete may change the right-hand side. A long sequence of
silent rearrangements before one logical update would not establish bounded
update recourse. A single binary request marker removes that specific gap
in a precisely restricted model.

## 2. Model and statement

Fix integer matrices `A` and `B` with `d` columns. There are `N` blocks
`x_i in Z^d`, with coordinate bounds `l_i<=x_i<=u_i`, and constraints

    A x_i = b_i;        sum_i B x_i = b_0.

The matrices and block dimension are independent of `N`; right-hand sides
and box bounds may vary. Fix a finite request-template set indexed by `t`.
Template `t` has local increment `c_t` and global increment `d_t`.
A request `(j,t)` changes only `b_j` to `b_j+c_t` and `b_0` to `b_0+d_t`,
keeping all coordinate bounds unchanged. It is admitted only if a post-state
exists. Different semantics require a separate reduction to this model.

Let `C` and `D` have columns `c_t,d_t`, and define fixed augmented matrices

    A' = [A, -C];        B' = [B, -D].

Let `g=g(A',B')` be a uniform bound on the number of nonzero blocks of a
Graver element of the augmented N-fold matrix.

**Corollary.** From every feasible current state, every admitted single
request has a feasible post-state differing in at most `g` blocks. This is
an existence and support bound. It is not a bound on the time to locate
those blocks or publish them consistently.

## 3. Proof

Add a marker vector `r_i` of dimension equal to the fixed template count
to each block. All marker entries are zero initially. Let `e(j,t)` be the
marker array with a single one at block `j`, template `t`.

The augmented equations are

    A x_i - C r_i = b_i;
    sum_i (B x_i - D r_i) = b_0.

Take any feasible post-state `y`. Then `(x,0)` and `(y,e(j,t))` satisfy
the same augmented equations. Their integer difference
`z=(y-x,e(j,t))` belongs to the augmented kernel. Write it as a sum of
sign-compatible Graver elements (repeating elements for positive integer
coefficients if necessary).

Each marker coordinate other than `(j,t)` has total difference zero, so
every summand is zero there. The distinguished marker has total difference
one, with nonnegative integer summands. Therefore exactly one summand `h`
has marker one. Its other marker coordinates are zero. Because `h` is
sign-compatible with `z` and no coordinate exceeds `z` in magnitude,
`x+h_x` lies coordinatewise between `x` and `y`. It obeys every unchanged
box bound. Applying the augmented kernel equations to `h` gives

    A h_x,i = c_t if i=j, otherwise 0;
    sum_i B h_x,i = d_t.

Thus `x+h_x` is already a post-state for the requested change. No other
summand needs to be performed first. Finally, `h` touches at most `g`
augmented blocks, hence no more than `g` data blocks. QED.

For binary data blocks the amount of changed logical coordinates is at
most `d*g`. If arbitrary integer counters can change by large amounts,
block support alone does not bound transported payload bytes. A request
batch with several marker ones no longer has a unique marked summand;
its appropriate bound and intermediate admission semantics require care.

## 4. Exact finite witness

Use `x_i=(a_i,b_i) in {0,1}^2`, initially `a_i+b_i=1` for each block.
The two global sums count A-type and B-type objects. A request at `j`
activates one extra occupancy unit there and inserts one A-type object:

    c=1;      d=(1,0);
    A'=[1,1,-1];
    B'=[[1,0,-1],[0,1,0]].

If block `j` initially contains B, add A in that block. If it contains A,
admission requires a B somewhere else; change that B block to A and put B
in `j`. At most two data blocks change, regardless of `N`. This simple
example is not a novel allocator. It demonstrates that the marked summand
can satisfy a cross-fiber update directly, including a nonlocal case.

`verify_marked_graver.py` enumerates all old binary states, request blocks,
and feasible post-states for `1<=N<=5`. For each chosen post-state it finds
a conformally compatible marked move and independently tests that the move
has no nonzero proper conformal kernel subvector. It also checks that the
move itself satisfies the post-request constraints. Its saved JSON contains
the enumerated counts and a two-block example. It does not compute the full
Graver basis or infer a general stabilization constant from small tests.

## 5. Prior art and exact research boundary

Two negative controls delimit the statement. First, let old key `i` occupy
slot `i` and permit it only in `i` or `i+1`, for `0<=i<n`. Inserting a new
key constrained to slot zero forces every old key into its successor slot:
exactly `n` keys move. The checker enumerates this for `1<=n<=8`; the
forcing chain proves it for all n. Encoding these distinct identities and
adjacent-slot constraints introduces a growing coupling system, not the
fixed global matrix required above. Counting only record types would erase
the obstruction and would change the exact-key problem.

Second, take the local equality `x1+x2=1` with old data `(1,0)`, new data
`(0,1)`, and a marker whose c,d are zero. If the request additionally changes
the upper bound on x1 to zero, the marked Graver element is merely the marker
unit vector. Applying it leaves data `(1,0)` outside the new box. The marked
proof cannot absorb a changed bound without an explicit augmented reduction.
This countercontrol is also saved by the checker.

Primary N-fold source: De Loera, Hemmecke, Onn and Weismantel, *N-fold
integer programming*, Discrete Optimization 5 (2008), DOI
<https://doi.org/10.1016/j.disopt.2006.06.006>, author PDF
<https://www.math.ucdavis.edu/~deloera/RECENT_WORK/nfold1.pdf>.
Proposition 4.1 states bounded-type stabilization, crediting earlier work
of Hosten–Sullivant and the Higher Lawrence theory of Santos–Sturmfels.
Theorem 4.2 proves the constructive lifting from all placements of the
fixed `g`-block basis; that direct construction has `O(N^g)` vectors and
`O(N^(g+1))` total encoding length. This explicitly demonstrates that a
bounded support theorem need not supply cheap move discovery.
The general augmentation definitions and fixed-block use were also
read in Hemmecke–Onn–Weismantel, <https://arxiv.org/pdf/0710.3003>.
Sensitivity/proximity theory is an obvious prior-art family; a search found
Cook–Gerards–Schrijver–Tardos (1986) and later block-structured proximity
papers. This audit does not claim to have exhausted that literature or
established novelty for this elementary marked corollary.

The substantive open storage problem is to build an **exact** representation
whose decoder, distinct keys, allocation bounds, and permitted updates fit
fixed templates. Per-key global rows that grow with the live-key count
invalidate the fixed-matrix premise. Replacing distinct objects by type
counts is insufficient unless exact identity handling is separately proved.
This theorem is over integer equalities and coordinate boxes. A GF(2)
parity constraint from #18/#19 is not that model: an integer lift needs
explicit carry/slack variables and bounds, and one must re-check fixed
block structure and decoder semantics after the lift.
Mathematically g depends on the augmented matrices, not on the number of
blocks or their box right-hand sides. If an application expands the matrices
with bucket capacity, machine-word width, allowed key universe, or an
exponential catalogue of templates, those dependencies must be exposed;
calling the resulting g a practical constant would be unjustified.

Even after such a representation exists, the theorem supplies no fast
locator for the marked Graver move. A global scan may be necessary in a
naive implementation. Maintaining a move index introduces query/update
metadata and another lifecycle. The promising staged task is therefore:

1. Prove one exact finite representation and its request-template reduction.
2. Derive a small explicit move family and either an efficient maintained
   selection certificate or an information lower bound for selecting a move.
3. Compose the bounded simultaneous change with a reader/publication/crash
   protocol; all intermediate observations must preserve the engine contract.

These are separate scientific acceptance stages. A slow first construction
can still establish the first one. An inability to map arbitrary keys into
fixed templates would limit this corollary's scope, not disprove every
implicit-layout or finite-combination research direction.
