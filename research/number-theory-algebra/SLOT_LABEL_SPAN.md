# Fixed linear codes covering all permutations of distinct slot labels

Date: 2026-11-29. Targeted mathematical appendix for the same C8 research track. No code, timing, Git change, or new formal-proof execution. This is an elementary span calculation, not an originality claim or a universal dictionary lower bound.

## 1. Exact affine and linear spans

Let F be any field, n>=2, and L={l_1,...,l_n} a set of n distinct elements of F. Let P(L) be all coordinate permutations of this label vector and put S=sum(L). Then

\[
\operatorname{aff}_F P(L)=H_S:=\{x\in F^n:\textstyle\sum_i x_i=S\},
\qquad \dim H_S=n-1.
\]

**Proof.** Every permutation has coordinate sum S. For any distinct coordinate positions i,j, choose a permutation placing two distinct labels a,b there. Subtract the permutation with those labels exchanged. The difference is

\[
(a-b)(e_i-e_j).
\]

Since a-b is nonzero, it is invertible in F. Thus the direction space of the affine hull contains every e_i-e_j. Those vectors span H_0: the n-1 vectors e_i-e_n are independent, and each zero-sum x equals sum_(i<n) x_i(e_i-e_n). The direction space is also contained in H_0, so equality follows. This proof is valid in characteristic two and when the characteristic divides n; it never divides by n.

Consequently,

\[
\dim_F\operatorname{span}_F P(L)=
\begin{cases}
n-1,&S=0,\\
n,&S\ne0.
\end{cases}
\]

For S=0 the affine hull already is the linear hyperplane H_0. For S!=0, differences span H_0 and any permutation lies outside it, adding the missing dimension.

## 2. What this implies for a fixed code

Suppose a **fixed** F-linear decoder A:F^m->F^n must represent every vector in P(L), although the encoder may choose a different z for each permutation. Then P(L) is contained in im(A), so

\[
\operatorname{rank}(A)\ge n-1\quad(S=0),\qquad
\operatorname{rank}(A)=n\quad(S\ne0).
\]

These are tight representation-rank bounds: choose image H_0 in the first case, and all F^n in the second. In particular m must be at least the stated rank.

For a **fixed affine** decoder z↦b+Az, rank n-1 is both necessary and sufficient for every S. Choose sum(b)=S and im(A)=H_0. The offset is fixed for the fixed label set; its representation or maintenance is not automatically free when labels, occupancy or the decoder change.

The hypothesis “every permutation under one fixed decoder” is essential. An algorithm may enforce a smaller reachable assignment set, change its decoder, move/relabel rows, or use nonlinear decoding and extra metadata. This argument then applies only after those choices are frozen and their permitted assignments identified. It does not prove that an arbitrary exact dictionary must keep n-1 field symbols of extra metadata; retained key arrays may be scanned without an auxiliary linear code.

## 3. All labels in F_(2^w) and a grounded cycle

For n=2^w and w>=2, let L be the entire field. Its sum is zero: in any F2 basis each coordinate bit occurs 2^(w-1) times, an even number. The exception w=1 matters: the sum in F2 is 1.

A cycle-incidence decoder represents all zero-sum vectors with at most two symbol probes, but it saves a symbol only after one potential is fixed externally. Use z_0=z_n=0 and store z_1,...,z_(n-1). Decode

\[
x_i=z_i-z_{i-1}\quad(1\le i\le n).
\]

In characteristic two the subtraction is XOR. The two boundary rows have one stored input; the other rows have two. The outputs telescope to zero sum, and every zero-sum x is represented by

\[
z_t=\sum_{i=1}^{t}x_i\quad(1\le t<n).
\]

Thus the decoder has rank n-1 and stores n-1 symbols. An ungrounded n-potential cycle still stores n symbols despite having one gauge degree of freedom; rank deficiency alone is not a physical saving.

There is also a useful update caveat that respects the restricted label family. Swap distinct labels at positions i<j. The prefix representation changes by one nonzero field element exactly at z_i,...,z_(j-1), hence changes **j-i** stored symbols. A legal permutation transposition can therefore require n-1 repairs in this specific fixed cycle representation. This is not a lower bound for all rank n-1 codes: directly storing the first n-1 outputs has different query/update costs.

## 4. What B=8, w=3 actually buys

With all eight F8 labels, packed direct labels need 8·3=24 logical bits; the grounded cycle needs 7·3=21 bits. Both fit in three bytes and in one ordinary 32- or 64-bit word. The rank calculation therefore demonstrates a three-bit logical saving, not a smaller machine-word allocation or a faster lookup. Component/row-location metadata, bit extraction, repair and exact membership must still be charged.

This example uses all labels 0,...,7, including zero as a valid slot label. It cannot retain the earlier C1 convention that zero means “invalid.” When all eight field outputs name slots, the field-valued decoder alone has no invalid-label region for rejecting absent keys. Full-key verification or a separate absence test remains necessary.

The cycle's row/endpoints must also be recoverable from the queried key without already doing the original dictionary lookup. Arbitrary native V stays in separate physical slots; this calculation concerns routing labels, not XOR-coding Rust object representations.

## 5. Prior-art and contribution qualification

The swap vectors e_i-e_j and the single coordinate-sum relation are elementary linear algebra. Classical permutation-orbit geometry already uses the corresponding real affine hyperplane; see Alexander Postnikov's [author-hosted introduction to *Permutohedra, associahedra, and beyond*](https://math.mit.edu/~apost/papers/permutohedron.pdf), dated November 21, 2004, and the [2005 arXiv record](https://arxiv.org/abs/math/0507163). That real-polytope source is a prior-art pointer, not a citation asserting it proves the finite-field statement above. The field-independent proof is provided explicitly here.

The cycle/prefix-sum representation is ordinary incidence algebra and a single parity constraint. No new theorem, compression breakthrough, hardware advantage or priority claim is made. Its useful role is a scoped boundary: allowing arbitrary distinct label permutations removes most of the rank-deficiency escape, while still permitting exactly one affine degree of freedom and leaving restricted-reachability, nonlinear representation and update-cost questions open. This appendix does not alter or delay the completed C8 certificate.
