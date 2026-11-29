# Independent review of the multiple-period tradeoffs

Date: 2026-11-29, Asia/Shanghai. Reviewer: the #24 future-observability
researcher, separate from the assembled theorem package's author. Some
polynomial-closure proof ideas were supplied by this reviewer during the
investigation; the review is an independent full derivation and scope check,
not a claim of external review or independent discovery of every ingredient.
No script, Rust test or benchmark was run.

Reviewed file: `MULTIPERIOD-TRADEOFF.md`.

Reviewed SHA256:
`60c4305dabf14a33183b6ffa6f8e9ef9c0f245afd3848c8ad54a5ba836d12075`.

## Disposition

**Accepted for all four theorems and their stated endpoint constructions.**
The cell alphabet, source-free interface, fixed decoder/public parameters,
arbitrary legal updates and distinction between logical and physical states
are explicit. The result correctly stops short of a general probe/write
Pareto frontier or a complete multiple-background convolution engine.

## Information and future equivalence

The kernel of all folds consists exactly of polynomials divisible by every
z^d-1, hence by their polynomial least common multiple H. Since H divides
z^q-1, the degree-<q kernel has dimension q-deg H, including when repeated
factors occur. Reduction modulo H determines every requested remainder.
Every degree-<deg H remainder is attained, proving rank R and exactly Q^R
logical states over the finite field.

Known point additions induce known increments of every fold. They preserve
the indistinguishability of any two sources in the same kernel fiber, so the
current quotient is also the exact future quotient for this interface.
Allowing raw point queries would change that quotient; the document states
this boundary and does not give auxiliary folds free access to a raw source.

## One changed cell and physical multiplicity

The stacked point-update column contains one unit in every period block.
Two columns are proportional exactly when they are equal, and equality is
equivalence of indices modulo the integer lcm ell. Since ell divides q,
there are exactly ell nonzero projective directions. Multiplying them by
the Q-1 nonzero deltas gives ell(Q-1) different logical successors from
every state. These force distinct one-cell physical neighbors, proving
m>=ell even for nonlinear, noncanonical representations.

The stronger reachable-state bound was independently checked directly.
Let X be uniform on a nonempty closed reachable set A in a Q-ary Hamming
graph. A coordinate fiber of size t contributes t-1 internal neighbors and
conditional entropy log_Q(t). For 1<=t<=Q,

    t-1 <= (Q-1) log_Q(t).

Summing fiber contributions and using conditioning/entropy chain rules gives

    average_degree(A)
      <= (Q-1) sum_i H_Q(X_i | X_-i)
      <= (Q-1) H_Q(X)
       = (Q-1) log_Q |A|.

Forward closure under legal updates suffices: all the required distinct
physical successors belong to A, so its internal degree is at least
ell(Q-1). Thus |A|>=Q^ell, independently of the allocated number of cells.
All Q^R logical states are reachable by the legal raw-coordinate additions,
which span the quotient. Dividing the physical count by Q^R gives the claimed
average representation multiplicity and rules out canonical one-write
encoding when ell>R. The argument does not require physical update routines
to be invertible.

The ell-fold construction reaches every vector in F_Q^ell, changes one bin
per input and decodes each d-bin by exactly ell/d summands. Its fiber size
Q^(ell-R) is uniform because its decoding map is linear and onto. Its
initialization, query accumulation and retained extra distinctions are
charged rather than called free or hidden in an event history.

## One probe and distinct observed values

Every requested query row is nonzero. Distinct bins of one period have
disjoint supports; bins from distinct periods have different support sizes.
Thus no two rows are scalar multiples. Their joint linear range has Q^2
possibilities, whereas two fixed one-probe decoders sharing a single
Q-valued cell could yield at most Q output pairs. Each query consequently
needs a separate fixed first address. The no-free-routing premise is
essential and is correctly stated before this argument.

A nonzero source point addition changes one query output in every period.
Those k outputs are routed to distinct cells, so every such operation must
change at least k cells, regardless of extra unused memory or nonlinear
cell contents. The full fold cache attains S cells, k changes and one probe;
it has S-R independent stored constraints but a single physical encoding
per logical state. This redundancy is different from representation
multiplicity in the one-write construction.

## Two-period minimum space and unbounded families

For two periods, each modulo-g class gives one independent equality of old
and new bin totals. Keeping all d old bins and the e-g new bins indexed at
least g yields exactly R=d+e-g independent values. The omitted-bin formula
reads d/g old bins and e/g-1 new bins, and arbitrary point additions change
at most two retained cells. All initialization and reconstruction operations
are concrete. For nonnested periods, ell-R=(d-g)(e-g)/g>0, so the earlier
noncanonical-state bound rules out a canonical one-write implementation
even with extra slots; this construction attains the canonical optimum two.

For a pairwise-coprime period set, the only common polynomial factors are
those in z-1. In positive characteristic at most one period is divisible
by that characteristic, so all additional multiplicity of z-1 occurs in
that one polynomial and remains in the lcm. Therefore
R=1+sum(d-1), ell=product d and S=R+k-1 hold without a square-free premise.
The example d=3,e=4 and its three distinct space/access ledgers follow
exactly from the formulas; they are not execution evidence.

The link to `TWO-WRITE-RIGIDITY.md` states its extra restrictions correctly:
GF(2), coprime periods at least three, minimum-dimensional linear memory,
and at most two changed cells per input. It does not use that theorem to
exclude nonlinear encoders or arbitrary multi-probe/word models.

## Review limits and source stability

The general application to active coefficients requires that the declared
future family can isolate all of the listed periodic contributions. The
document states that condition and counts the independent high sources
separately. It does not assert the aggregate quotient alone preserves raw
point observations, sparse-defect migration or concurrent publication.

During review, the author corrected one general-family wording from an
out-of-scope two-period symbol to the exact S-R stored constraints. The
reviewed hash above includes that wording and the precise link to the
two-write theorem. No mathematics, checker or execution was repaired on
the basis of a failed experiment. A later change to these bytes requires
a new source identity and an appropriately scoped follow-up review.
