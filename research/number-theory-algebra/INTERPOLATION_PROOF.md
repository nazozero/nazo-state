# Bounded interpolation locator: specification, proofs, and falsification boundaries

Date: **2026-11-29**. This document is part of the same independent round-2 nazo-state study as `algebra_audit.md`. It does not use any other contemporaneous nazo-state research. It specifies a finite candidate for independent review, not an originality, performance, or production-readiness claim. No hardware benchmark or Rust implementation was performed by this subtask. The proposed checks below are explicitly **not reported as executed**.

## 1. Mathematical and storage model

Work in the prime field \(F=\mathbb F_{251}\). The only primes at most \(\sqrt{251}<16\) are 2, 3, 5, 7, 11, and 13; none divides 251, so division by a nonzero field element is defined. A page has \(B\leq8\) physical slots, numbered \(0,\ldots,B-1\), with labels \(\ell_i=i+1\in F\). The label 0 is not a slot label.

There are \(n\leq B\) occupied slots. Every occupied slot retains its complete exact key and its value, plus any visibility metadata required by the engine. Equal keys have equal hash residues

\[
r(k)=h(k)\bmod251.
\]

Distinct complete keys may have equal residues, and correctness must hold even if all keys collide. Neither uniformity nor collision resistance of \(h\) is required for the algebraic correctness proof. Those properties can only support explicitly conditional performance claims. Keys are unique as complete keys: inserting an existing key updates its record rather than creating a duplicate.

For every distinct occupied residue \(x\), designate one occupied slot \(\operatorname{rep}(x)\) as its representative. Keep this choice stable until that representative is removed. Define:

- \(S\): the set of distinct occupied residues; \(m=|S|\leq n\leq B\).
- \(L=\{\ell_{\operatorname{rep}(x)}:x\in S\}\): the set of representative labels, with \(|L|=m\).
- \(O\): the occupancy bitmap.
- \(C\): the bitmap of occupied nonrepresentative slots.
- \(R=O\mathbin{\&}\neg C\): the representative bitmap, restricted to the \(B\) valid bits.

The canonical polynomial state is

\[
P(X)=\prod_{x\in S}(X-x),\qquad
\deg Q<m,\qquad
Q(x)=\ell_{\operatorname{rep}(x)}\quad(x\in S).
\]

For the empty state, use \(P=1\) and \(Q=0\). The zero polynomial is understood to have degree below every nonnegative bound. Existence of \(Q\) follows from Lagrange interpolation. Uniqueness follows because the difference of two candidates has degree below \(m\) and at least \(m\) distinct roots over a field, so it is zero.

The field labels are **locators**, not payload values. Complete keys and arbitrary Rust payloads remain in physical slots. The locator therefore does not compress away key equality or the cost of retaining payloads. Its potential benefit is avoiding some slot inspections. The outer directory, page selection, page growth/splitting, synchronization, reclamation, expiration, transaction isolation, and persistence require separate specifications.

## 2. Exact lookup with repeated residues

Let \(H\) denote the polynomial actually evaluated. Candidate C1 uses \(H=Q\); candidate C2 below uses \(H=Q+cP\). Both satisfy

\[
H(x)=\ell_{\operatorname{rep}(x)}\quad(x\in S).
\]

For a query key \(k\), compute \(x=r(k)\), then:

1. Evaluate \(a=H(x)\) by Horner's rule.
2. If \(a\notin\{1,\ldots,B\}\), return absent. Otherwise let \(i=a-1\). If bit \(i\) is not set in \(R\), return absent.
3. Inspect representative slot \(i\). If its stored residue differs from \(x\), return absent. If the residue is stored outside the record, this can be a metadata comparison before loading key bytes.
4. Compare its complete key with \(k\). If equal, apply the engine's visibility rule and return the resulting value or absence.
5. Otherwise examine nonrepresentative slots marked by \(C\), skipping those with residues other than \(x\), and compare complete keys. Return the matching visible record if any, otherwise absent.

**No false negatives.** If a physically present key has residue \(x\), the interpolation invariant makes \(H(x)\) exactly its representative label, which is in \(R\). The representative residue equals \(x\). A representative key is found in step 4; a nonrepresentative key is found in step 5. An early rejection in step 2 or 3 is therefore impossible for a physically present key.

**No false positives.** A returned record must pass complete-key equality and visibility checks. A polynomial output which accidentally equals a label never suffices to return a value.

**No division on lookup.** Evaluation of \(P\) is unnecessary for this path. Storing \(P\) supports repair; it does not mean a read must evaluate both polynomials. Comparing the stored representative residue before loading a full key may already make C1 false candidates inexpensive. Any benchmark must preserve this optimization when comparing C1 with C2 and with ordinary fingerprint scanning.

**Repeated residues are not exceptional errors.** If all \(B\) keys share one residue, \(m=1\), the representative path remains correct and a query can inspect up to \(B\) complete keys. Lookup cost is \(O(m)\) field operations plus at most \(n\) record/key checks. A field residue cannot replace complete-key equality.

**Visibility and expiration.** A physically retained but expired record may stay in \(S\) until reclamation. It increases locator work without changing exact results if the same visibility rule is applied as in the baseline. An expired representative must not cause step 5 to be skipped for a *different* key with the same residue. For an equal complete key, uniqueness means no second record need be searched. This argument does not specify a clock protocol; the implementation must use the same clock snapshot/linearization rule as the comparator.

Under independent uniform residues, eight stored keys have collision probability

\[
1-\prod_{i=0}^{7}\frac{251-i}{251}\approx0.1065650093.
\]

This is a calculation under a stated model, not a measured collision rate. Repeated-residue cases must be tested and included in cost accounting, not ignored as practically impossible.

## 3. C1 repairs and their correctness

All polynomials in this section use ascending coefficients. Degree bounds refer to the old root count unless explicitly updated. Every mutation must preserve the entire page invariant before it becomes observable.

### 3.1 Add a previously absent residue

Suppose \(x\notin S\) and a new physical slot has label \(\ell\). Since \(P(x)\neq0\), define

\[
\alpha=\frac{\ell-Q(x)}{P(x)},\qquad
Q_{\mathrm{new}}=Q+\alpha P,\qquad
P_{\mathrm{new}}=(X-x)P.
\]

At an old root \(y\), \(P(y)=0\), so the old label is preserved. At \(x\), the definition of \(\alpha\) gives \(Q_{\mathrm{new}}(x)=\ell\). The degree of \(Q_{\mathrm{new}}\) is at most \(m\), hence below the new root count \(m+1\). Uniqueness proves this is the new canonical interpolant.

If \(P=\sum_{j=0}^{m}p_jX^j\), with \(p_m=1\), multiplication by \(X-x\) is

\[
p'_0=-xp_0,\qquad
p'_j=p_{j-1}-xp_j\;(1\leq j\leq m),\qquad
p'_{m+1}=1.
\]

It takes \(O(m)\) field operations, one inverse for \(\alpha\), and \(O(m)\) coefficient writes. A descending in-place loop can preserve the old coefficients, but the correction of \(Q\) must use the **old** \(P\). Inserting a ninth occupied key is an outer-page problem; the bounded representation does not define an overflow policy.

If a new complete key has an already present residue, insert it as a nonrepresentative slot and set its \(C\) bit. The roots, representative labels, \(P\), and \(Q\) do not change. An update of an already present complete key also does not change these polynomials if its slot remains stable.

### 3.2 Remove the only key at a residue

Suppose \(x\in S\) has no other physically occupied key at that residue. Divide out its factor:

\[
D(X)=\frac{P(X)}{X-x},\qquad \deg D=m-1.
\]

With ascending coefficients, synthetic division gives

\[
d_{m-1}=p_m=1,\qquad
d_j=p_{j+1}+xd_{j+1}\quad(j=m-2,\ldots,0).
\]

The division remainder is \(p_0+xd_0=P(x)=0\). Let \(q_{m-1}\) be the coefficient of \(X^{m-1}\) in \(Q\), including zero when its actual degree is smaller. Then

\[
P_{\mathrm{new}}=D,\qquad
Q_{\mathrm{new}}=Q\bmod D=Q-q_{m-1}D.
\]

Only one leading coefficient needs eliminating because \(\deg Q\leq m-1=\deg D\). The result has degree below \(m-1\). At any remaining root, \(D\) vanishes, so all surviving labels are preserved. This costs \(O(m)\) field operations with no inverse.

For \(m=1\), \(D=1\) and the remainder is zero, giving the specified empty state. Implementations must clear obsolete high coefficients or ensure all later arithmetic respects the current degree bound; stale coefficients must never silently enter a later lookup or update.

### 3.3 Change the representative at one existing residue

Suppose \(x\in S\) remains a root but its representative changes from label \(\ell_{\mathrm{old}}\) to \(\ell_{\mathrm{new}}\). Let

\[
D=P/(X-x),\qquad
d=D(x)=P'(x)=\prod_{y\in S\setminus\{x\}}(x-y)\neq0.
\]

The Lagrange polynomial \(D/d\) equals one at \(x\) and zero at every other root. Therefore

\[
Q_{\mathrm{new}}
=Q+(\ell_{\mathrm{new}}-\ell_{\mathrm{old}})\frac{D}{D(x)},
\qquad P_{\mathrm{new}}=P.
\]

This preserves all other labels and changes exactly the required one; its degree stays below \(m\). Cost is \(O(m)\) field operations and one inverse.

Deleting a nonrepresentative needs no polynomial repair. Deleting a representative with siblings promotes one sibling and uses this correction. The promoted slot is removed from \(C\), the old representative becomes vacant, and the occupancy and representative masks change consistently.

**Slot movement is a semantic update.** A swap-remove or compaction which moves a representative to another physical slot changes its label and therefore requires this correction. If two representatives move, both prescribed values change. Stable slots avoid these otherwise hidden repairs; the proof does not authorize moving records without updating their locator labels.

### 3.4 Why the updates are constructive but not a complexity breakthrough

The formulas use a bounded number of explicit finite-field additions, products, and inverses. They need no choice principle, algebraic-cycle existence result, infinite limit, or number-theory conjecture. With unbounded \(m\), they give linear evaluation and update costs, not constant-time dictionaries. Setting \(B=8\) bounds the page cost but leaves the directory and placement problem untouched.

## 4. C2: tune the extension away from the roots

### 4.1 Family and exact finite bound

For \(c\in F\), let

\[
H_c(X)=Q(X)+cP(X).
\]

Its degree is at most \(m\), one larger than the canonical degree bound, and it agrees with \(Q\) on every root. Define the number of *absent-residue representative candidates*

\[
F(c)=\bigl|\{x\in F\setminus S:H_c(x)\in L\}\bigr|.
\]

Fix \(x\notin S\). Since \(P(x)\neq0\), the map \(c\mapsto Q(x)+cP(x)\) is a bijection of \(F\). Exactly \(m\) choices of \(c\) give an output in \(L\). Double-counting pairs \((c,x)\) therefore gives

\[
\sum_{c\in F}F(c)=(251-m)m.
\]

Consequently,

\[
\min_c F(c)\leq
\left\lfloor\frac{(251-m)m}{251}\right\rfloor
=\left\lfloor m-\frac{m^2}{251}\right\rfloor.
\]

For \(1\leq m\leq8\), \(0<m^2<251\), so this bound is **\(m-1\)**. For \(m=0\), use the empty locator and reject every query; tuning is unnecessary.

This is a deterministic existence statement over 251 explicitly enumerable coefficients, and the construction below finds such a coefficient. It is not a probability-of-correctness statement: the complete-key checks make results exact for every coefficient.

### 4.2 Precisely what the bound counts

All \(m\) roots necessarily map into \(L\). A tuned page has at most

\[
m+F(c)\leq2m-1
\]

residues which pass the representative-label gate. An absent **complete key** can share a residue with a present key. Thus, under the explicitly additional model that absent-key residues conditional on this page are uniform over all 251 field elements, its candidate-record probability is at most \((2m-1)/251\). Conditional on the residue being outside \(S\), the bound is \((m-1)/(251-m)\).

Neither claim holds as an average-time guarantee under arbitrary query distributions. Queries may concentrate on one accepted residue; a hostile distribution may force the collision fallback repeatedly. The page directory and residue extraction may also correlate, so unconditional hash uniformity cannot simply be substituted for the conditional model.

The label set in the proof is **\(L\), the representative labels**, not every physical slot label and not every occupied label. A kernel which only checks `1 <= a <= B` can inspect vacant or nonrepresentative slots that the theorem never counted. A kernel which checks occupancy but not the representative mask can still inspect nonrepresentative slots. It must use \(R=O\mathbin{\&}\neg C\) before inspecting a candidate record if it wants the stated candidate count. An alternative bound may be derived for a larger acceptance set, but it is a different bound.

If the representative residue is stored cheaply and checked before full key access, an absent-residue candidate can be rejected without loading complete key bytes. Report separately the counts for label acceptance, record/residue metadata access, full key comparison, collision fallback, and returned payload. Treating every accepted label as a cold payload access would exaggerate the achievable saving.

### 4.3 C1 is already better than a random mapping in some states

For \(m\geq2\), distinct representative labels imply that canonical \(Q\) is nonconstant. Write \(d=\deg Q\leq m-1\). For each \(\ell\in L\), the nonzero polynomial \(Q-\ell\) has at most \(d\) roots, and exactly one prescribed root in \(S\). Hence

\[
F(0)\leq m(d-1)\leq m(m-2).
\]

The preimage sets for different labels are disjoint, justifying the sum. In particular:

| Root count | C1 fact | C2 implication |
|---|---|---|
| 0 | Empty page | No tuning needed |
| 1 | Constant \(Q=\ell\), so all 250 absent residues pass the label gate | Any nonzero \(c\) makes \(H_c\) affine and bijective; \(F(c)=0\) |
| 2 | \(Q\) is already affine and bijective; \(F(0)=0\) | Keep \(c=0\); extra degree/evaluation is unnecessary |
| 3–8 | \(F(0)\leq m(m-2)\), with actual count state-dependent | A minimizing coefficient gives \(F\leq m-1\) and cannot be worse than \(c=0\) in this count |

Thus C2 need not improve every state. The singleton case has a closed-form tuning choice and must not be charged the general histogram unnecessarily. Conversely, the reduction of a finite candidate count is not yet a reduction of elapsed time.

**Nonlinear witness for independent selector validation.** Let the roots be \(0,1,3\), with corresponding labels \(1,2,3\). Then \(Q(X)=1+43X+209X^2\) and \(P(X)=X(X-1)(X-3)\) in \(F\). Direct finite evaluation gives \(F(0)=3\), with the extra preimages 7, 6, and 4 respectively. Choosing \(c=1\) makes the count worse, \(F(1)=6\). Enumeration of all 251 coefficients finds the first minimum at \(c=13\), with \(F(13)=0\), and histogram checksum 744. Thus arbitrary nonzero tuning is insufficient beyond the singleton case. Tests whose roots and labels are both arithmetic progressions mostly exercise an affine \(Q\), where \(c=0\) already has zero false preimages; they do not adequately test nontrivial coefficient selection.

### 4.4 Construct the exact histogram without testing every polynomial

Initialize 251 integer counters `hist[c] = 0`. For each \(x\in F\):

1. Evaluate \(p_x=P(x)\). If zero, skip this root.
2. Evaluate \(q_x=Q(x)\) and find \(p_x^{-1}\).
3. For each actual representative label \(\ell\in L\), increment

\[
\operatorname{hist}\left[(\ell-q_x)p_x^{-1}\right].
\]

For a fixed \(x\), different labels give different coefficients, so each coefficient is incremented at most once by that residue. The final histogram equals \(F(c)\), not an estimate. Its checksum is

\[
\sum_c\operatorname{hist}[c]=(251-m)m.
\]

Choose a minimizing coefficient, with a deterministic tie rule, then materialize \(H=Q+cP\). It takes one additional stored coefficient compared with C1, rather than a separate evaluation of \(P\) on every query. A 16-bit histogram needs 502 bytes of temporary storage. Every individual counter is at most \(251-m\leq250\) for nonempty pages, so an 8-bit histogram is also mathematically sufficient; the checksum itself can be as large as 1,944 and needs a larger accumulator.

Horner evaluations and label increments take \(O(251m)\) field operations. There are at most \(251-m\) inversions, unless a shared verified inverse table or a batch method is used. A table indexed by the 251 canonical field values uses 251 bytes with an explicit invalid/unused entry for zero; a direct exponentiation uses \(a^{249}\) and \(O(\log251)\) multiplications. State which implementation was used and charge initialization/cache effects as appropriate. The final minimum scan takes \(O(251)\), and materialization takes \(O(m)\).

The same histogram can start from any \(H\) of degree at most \(m\) satisfying the root labels. Since \(H=Q+c_0P\), the family \(H+cP\) is exactly the same affine family with shifted coefficient indices. Preferring increment \(c=0\) among minimizing candidates can avoid a rewrite of an already optimal \(H\).

### 4.5 Repairing a tuned polynomial

It is unnecessary to store both the canonical \(Q\) and tuned \(H\). Store \(P\) and \(H\), together with the degree/root-count metadata.

**Add a new root.** Use

\[
H_{\mathrm{new}}=H+\frac{\ell-H(x)}{P(x)}P.
\]

If \(H=Q+c_0P\), substitution cancels \(c_0\), leaving the canonical interpolant of the new \(m+1\) roots, of degree at most \(m\). Update \(P\) as before. A new optional tuning step then uses the new root polynomial. The old false-candidate guarantee does not automatically become a guarantee for the new page.

**Remove a unique root.** Compute \(D=P/(X-x)\) and \(H\bmod D\). Since \(\deg H\leq m\) and \(\deg D=m-1\), at most two leading terms must be eliminated, so the repair remains \(O(m)\). Equivalently, first normalize \(Q=H-h_mP\), where \(h_m\) is the leading coefficient against the monic \(P\), then use the C1 removal formula. For \(m=1\), the remainder modulo 1 is zero. Optional tuning follows with the new \(P\).

**Change a representative.** The same Lagrange correction applies:

\[
H_{\mathrm{new}}=H+(\ell_{\mathrm{new}}-\ell_{\mathrm{old}})D/D(x).
\]

Root correctness is preserved, but the prescribed output and set \(L\) change. Retune or explicitly relinquish the candidate-count guarantee until the next tuning. Inserting/deleting a nonrepresentative while retaining the same representative, or updating a value/TTL without changing slots, leaves \(S\), \(L\), and the tuning guarantee unchanged.

An implementation may use lazy retuning to amortize work. It must then distinguish “correct locator” from “currently certified \(F\leq m-1\) locator.” Correctness persists without retuning, but the quantitative guarantee does not. An experiment must account for every retune and rebuild; neither may be omitted as setup if the measured workload changes the relevant roots or labels.

### 4.6 Read/write break-even model

Let \(F_1\) and \(F_2\) be the *measured exact finite counts* before and after tuning for a fixed page state. Assume, only for this model, absent-key residues are uniform conditional on this page. Let \(\alpha\) be the fraction of reads for absent complete keys. Let \(K\) be the observed mean cost of an avoided off-root candidate inspection, and \(E\) be the incremental per-read evaluation/gating cost of C2. Then a first-order estimate of per-read saving is

\[
D=\alpha\frac{F_1-F_2}{251}K-E.
\]

The root-residue candidate probability cancels between representations. If \(T\) is the additional mutation/tuning cost, \(R\) reads between relevant mutations only amortize it when

\[
D>0\quad\text{and}\quad R>T/D.
\]

Use denominator \(251-m\) instead only for a workload explicitly conditioned on off-root residues. Caches, instruction dependencies, branch behavior, update mixtures, synchronization, and page placement can make this additive model inaccurate; it is a falsifiable planning calculation, not a substitute for measurement. No values of \(K,E,T\), or throughput are assumed here.

## 5. Space and arithmetic accounting

C1 can use \(B+1\) field bytes for \(P\), and \(B\) field bytes for \(Q\). C2 can use \(B+1\) bytes for each polynomial, giving 18 coefficient bytes at \(B=8\), before root count, masks, alignment, residues, complete keys, payloads, directory, locks, or persistence information. The leading coefficient of monic \(P\) can in principle be implicit; any such saving requires consistent degree handling. These counts are representation components, not `size_of` measurements of a Rust type.

Canonical field values are in \(0,\ldots,250\). A widened 16-bit product is at most \(250^2=62500<65536\); a sum of two canonical values is at most 500. Subtraction can use \(a+251-b\), whose intermediate lies between 1 and 501 for canonical values. Reduce after every arithmetic operation. Summing several unreduced products in 16 bits can overflow and is not justified by the single-product bound. A nonzero inverse can be computed by \(a^{249}\), or taken from an independently verified table. A zero inverse must never be requested by a valid repair; the invariant proves why.

Safe Rust with arrays and checked/index-proven access suffices. No `unsafe`, architecture-specific vector instruction, custom allocator, async runtime, or object-model assumption is required for this finite prototype. The eventual project implementation is to use Rust **1.100.0**, Edition **2024**, as required by the user; this document does not claim to have verified or compiled that toolchain.

Compared with a direct residue/fingerprint scan, Horner evaluation has a chain of dependent modular multiplies. A scan of at most eight compact residues may be very cheap, and an existing directory can dominate total cost. These are concrete reasons the candidate may fail even when its field-level rejection bound improves. A fair falsification baseline should include an ordinary exact page with the same stable slots, the same masks/residues, and the same key/payload ownership.

## 6. Metadata lower bounds: model first, conclusion second

### 6.1 Entire exact dictionary state

For a universe of \(U\) possible keys, an exact dictionary with exactly \(n\) keys and independent \(b\)-bit values has

\[
\binom Un\,2^{nb}
\]

possible abstract states. If its stored state is the only information available to the query algorithm, two different abstract states cannot share an encoding: either some membership answer or some value differs. A fixed-length encoding therefore needs at least

\[
\left\lceil\log_2\binom Un+nb\right\rceil
\]

bits. Analogous deadline terms can only be added after defining how deadlines are observable and which values they can take. This elementary counting proof does not by itself establish a cache-probe or update lower bound.

### 6.2 Auxiliary index metadata is a different object

If complete keys and payloads are already retained in an externally inspectable array, an exact lookup can scan that array with **zero extra locator bits**. There is no unconditional positive lower bound on *additional* index metadata without restricting probes, scan time, address access, preprocessing, or retained information. Do not apply the entire-dictionary bound to a locator while silently excluding its key array.

For one deliberately stronger toy model, suppose a descriptor alone must return an exact partial injection from an \(m\)-element subset of \(\mathbb F_{251}\) to \(B\) labels, returning absence elsewhere, with no record probes. The number of such maps is

\[
\binom{251}{m}(B)_m,
\quad (B)_m=B(B-1)\cdots(B-m+1).
\]

It needs the ceiling of the base-two logarithm of that number of bits. If the root set is already known to the decoder without charged probes, arbitrary label assignments alone require \(\lceil\log_2(B)_m\rceil\) bits. For \(B=m=8\), these are about 63.6098 bits for the complete partial injection and 15.2992 bits for the assignment given its roots. These are arithmetic calculations, not measured storage use.

The locator here does **not** satisfy the toy model: it may output a label on an absent residue and relies on retained records for exact rejection. Therefore the toy bound must not be cited as a direct lower bound for C1/C2 metadata. Conversely, field residues alone cannot encode arbitrary complete keys; collisions require the retained equality evidence or a genuinely injective encoding of the full universe.

### 6.3 Retrieval literature has different semantics

Recent retrieval structures can store values with little key information precisely because absent queries need not be rejected and operation preconditions supply membership knowledge. The 2026 [Resizable Retrieval](https://arxiv.org/html/2606.15944v1) paper states this distinction explicitly. It is relevant prior art for encoded values and dynamic resizing, but a direct benchmark with exact misses must add the missing semantics and space. A theorem about retrieval overhead is not automatically a theorem about an exact state store.

## 7. Counterexamples which prevent invalid transfers

### 7.1 Zero divisors invalidate root membership

In \(\mathbb Z/8\mathbb Z\), take roots \(S=\{1,3\}\) and query 5. Then

\[
(5-1)(5-3)=4\cdot2=0\pmod8,
\]

although 5 is neither root. `wrapping_mul` does not implement the field argument. Full-key comparison can restore exactness, but it cannot restore an invalid root-count or inverse argument for that ring. Using CRT over noncoprime or incompletely specified factors has the same need for a fresh proof.

### 7.2 Sparse equations need not have sparse repairs

Over \(\mathbb F_2\), encode values using

\[
v_i=z_i+z_{i+1}\quad(0\leq i<n-1),\qquad
v_{n-1}=z_{n-1}.
\]

Every query equation uses at most two cells; the matrix is upper triangular with unit diagonal and is invertible. Toggling only \(v_{n-1}\) forces every \(z_i\) to toggle by backward substitution, giving \(n\) writes in this explicit materialized representation.

More generally, for a fixed invertible encoding \(Az=v\), a point update \(\Delta v=\delta e_i\) forces \(\Delta z=\delta A^{-1}e_i\). The number of affected materialized cells is the support size of that inverse column. Row sparsity alone gives no bound on it. This is a lower bound for this representation and update model, not an impossibility theorem for all dynamic retrieval structures; indirection, lazy corrections, changing matrices, or amortization change the model and must be charged.

### 7.3 Balanced switches need not connect legal placements

Let keys \(a,b,c\) have allowed slots \(a\to\{0,1\}\), \(b\to\{1,2\}\), \(c\to\{2,0\}\). Placements

\[
M_0=(a\mapsto0,b\mapsto1,c\mapsto2),\quad
M_1=(a\mapsto1,b\mapsto2,c\mapsto0)
\]

have the same row and column sums and are both legal. A pairwise swap from \(M_0\) always uses a forbidden edge: swapping \(a,b\) needs \(b\to0\), swapping \(b,c\) needs \(c\to1\), and swapping \(c,a\) needs \(a\to2\). There is no legal two-key exchange, although a three-key rotation reaches \(M_1\). A chordless alternating cycle on \(2t\) vertices yields the same obstruction at arbitrary size.

Thus the balanced-sign switching idea extracted from Hodge arguments cannot be transferred to sparse placement merely by matching row/column sums. Legal intermediate states, temporary slack, move lengths, and atomic publication require additional theorems. Allowing ordinary alternating paths/cycles leads into matching and cuckoo-hashing prior art.

### 7.4 Wrong acceptance masks invalidate C2's accounting

If slot 1 represents a residue and slot 2 contains a different key with the same residue, \(m=1\) but two slots are occupied. The theorem counts only output label 1. An implementation which also dereferences occupied label 2 incurs uncounted off-root candidates. Even an optimal affine C2 polynomial has a preimage for label 2. A representative mask is therefore part of the theorem's concrete implementation, not optional bookkeeping.

### 7.5 Algebraic correctness is not concurrent linearizability

Let representative slot 1 contain \(a\) and nonrepresentative slot 2 contain \(b\), with equal residues. A writer removes \(a\) and promotes \(b\). If a reader can observe the old locator returning label 1 after slot 1 has been cleared, or can observe the promoted bit removed from \(C\) before the locator changes to label 2, it may return absence for \(b\), although \(b\) was present throughout the operation.

Full-key comparisons prevent returning the wrong key but do not prevent this false miss. Use the same protection as the baseline (for example, a page lock covering invariant updates and relevant reads), or supply a separate publication/reclamation proof for immutable page snapshots. The sequential algebra does not authorize a seqlock over non-atomic Rust memory, unsynchronized pointer lifetimes, or a persistence protocol.

### 7.6 Geometric codimension is not finite-field probability

The formally nonzero polynomial \(X^{251}-X\) vanishes at every element of \(\mathbb F_{251}\). A nonzero determinant polynomial or a characteristic-zero codimension statement alone does not give a failure probability over a fixed finite domain. Degree bounds, actual finite-field structure, and the sampling/selection model must be included. C2 avoids this gap by an exact affine-bijection count, rather than an analogy to codimension.

## 8. Prior art and formalization status

The following primary sources were read on 2026-11-29. They support a strong boundary on originality claims:

- Emin Karayel, [Interpolation Polynomials (in HOL-Algebra)](https://isa-afp.org/entries/Interpolation_Polynomials_HOL_Algebra.html), AFP, 2022-01-29. The entry formalizes unique interpolation and counts bounded-degree interpolants over finite fields. Its statement immediately covers the fact that \(m\) constraints leave 251 degree-at-most-\(m\) interpolants.
- Emin Karayel, [Universal Hash Families](https://isa-afp.org/entries/Universal_Hash_Families.html), AFP, 2022-02-20; inspected [Carter_Wegman_Hash_Family theory](https://isa-afp.org/browser_info/current/AFP/Universal_Hash_Families/Carter_Wegman_Hash_Family.html), including `poly_cards`, `hash_prob`, `k_wise_indep`, and `k_universal`. The code proves finite-field polynomial hashing and its independence properties. C2 is a degree-at-most-\(m\) polynomial family conditioned on \(m\) prescribed values. At one additional point its value is uniform; two additional values are correlated because only one coefficient remains. Enumerating that coefficient derandomizes an elementary average bound. This is established algebraic hashing, not an original uniformity theorem.
- Chazelle, Kilian, Rubinfeld, and Tal, [The Bloomier Filter: An Efficient Data Structure for Static Support Lookup Tables](https://www.ee.technion.ac.il/~ayellet/Ps/nelson.pdf), SODA 2004. It studies exact prescribed values on fixed support with predominantly absent outputs elsewhere, including algebraic constructions. Updating values with fixed support is distinct from changing support. The general “locate present entries while rejecting most outsiders” objective is old.
- Hofmeier–Karayel, [Set Reconciliation](https://isa-afp.org/entries/Set_Reconciliation.html), AFP, 2025-12-03, already recorded in `algebra_audit.md`, formalizes characteristic-polynomial reconciliation. The characteristic polynomial itself is old, and a communication-efficient set-difference representation is not a constant-time lookup structure.

These formal artifacts are **Isabelle**, not Lean. This subtask inspected their published theory statements/source and did not perform a local Isabelle replay. The separate Hodge Lean audit, pinned source commit and validation limits are in `algebra_audit.md`. No Lean proof for this candidate has been written or claimed.

The remaining possible contribution is a rigorously costed representation/update/layout package, if it survives prior-art search and beats meaningful exact baselines. C1 and C2's elementary identities alone do not establish that contribution. The recent BSD/Hodge results supply proof questions and warnings, not dependencies for the correctness of this finite candidate.

## 9. Independent validation plan, not executed results

1. **Finite-state algebra.** For \(\mathbb F_{17}\) and \(B=3\), enumerate all distinct-root/slot-label assignments for \(m=0,1,2,3\). There are \(1+17\cdot3+\binom{17}{2}6+\binom{17}{3}6=4,948\) such states. Check all 17 query residues and every legal add-root, remove-root, and representative-label update against explicit interpolation/evaluation invariants. This explores transitions, not merely the implementation's internal formula copied into a test.
2. **Actual field boundary cases.** Exercise \(\mathbb F_{251}\), slot 8, holes in occupancy, residues 0 and 250, all-equal residues, distinct keys with equal residue, representative deletion with multiple siblings, replacement of complete keys, emptying/reusing a page, and degree-drop cases.
3. **Independent C2 counting.** For selected and exhaustive feasible states, compare the histogram construction against direct enumeration of all 251 coefficients and all 251 residues. Verify the checksum, the minimum, the \(m-1\) bound, the complete accepted-residue count, and the actual representative-mask gate. The direct evaluation and inverse-histogram algorithms should be separate to avoid sharing the same error.
4. **Mutation traces.** Compare complete exact map operations against a simple reference map using the same key equality and visibility clock. Include traces that add/remove collisions while retaining a representative, promote a representative, and change root count after tuning. Distinguish correctness from whether tuning is stale.
5. **Implementation audit.** Review array bounds, zero-inverse exclusion, widened products, high-coefficient reset, slot-label repair, and synchronization/borrow lifetime. The expected implementation needs no `unsafe`; any later introduction changes the audit scope.
6. **Performance rejection criteria.** After correctness and resource isolation, charge construction, retuning, mutations, collisions, directory and concurrency costs. Compare against a residue-scan page with identical exact semantics and with the same-toolchain baseline. A kernel advantage is not a full-engine advantage; comparison with Valkey/Kevy also needs matched isolation and durability.

No benchmark result, broad engine speedup, original-theorem claim, or completion of the overarching research follows from this proof document.
