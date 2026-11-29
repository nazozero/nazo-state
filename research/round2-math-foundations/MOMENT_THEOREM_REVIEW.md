# Independent review: exact first/second moment certificates for deadlines

Date: 2026-11-29 UTC. Scope: mathematical statements supplied by the research lead, evaluated independently of any storage-engine implementation. No nazo-state implementation, research branch, issue, or another researcher's candidate was read. This is a theorem screen. It establishes no new engine, novelty priority, hardware result, or full formal verification.

## Verdict

Both proposed sufficient conditions are correct, subject to the assumptions below. The real-valued condition is an immediate instance of the established Laguerre–Samuelson extremal bound. The integer condition is the exact minimum square sum of an integer vector with a specified total and at least one expired coordinate; elementary convex balancing proves it. Neither should be presented as a new mathematical inequality.

The integer refinement makes exactly the same acceptance decisions as the real test for every realizable integer moment tuple when `2 <= n <= 8`. A strict improvement first becomes possible at `n = 9`. More fundamentally, a concrete collision proves that `(n,S,Q)` alone cannot exactly determine whether a page contains an expired deadline. Scanning or additional information is necessary on some inputs.

## 1. Definitions and assumptions

Let `n >= 2`, let `d_1,...,d_n` be finite deadlines, let `h` be a threshold, and define

\[
S=\sum_{i=1}^{n}d_i,\qquad Q=\sum_{i=1}^{n}d_i^2.
\]

“Expired” means `d_i <= h`; “all live” means `d_i > h` for every coordinate. All arithmetic in the mathematical statement is exact. The real certificate allows real finite `d_i,h`; the integer certificate requires `d_i,h` to be integers. Both tests require the guard `S > n h`.

For the most transparent proof, center at the decision threshold:

\[
x_i=d_i-h,\quad T=S-nh=\sum_i x_i>0,\quad
R=Q-2hS+nh^2=\sum_i x_i^2,\quad m=n-1.
\]

The linear order is the ordinary real/integer order, not a modular or wrapping timestamp order. Empty pages and single-deadline pages are separate trivial cases: an empty set has no expired element; `n = 1` requires only comparing that deadline with `h`.

## 2. Real certificate: statement, proof, equality

The proposed condition is

\[
S>nh,\qquad
D=S^2-(n-1)Q-2Sh+nh^2>0.
\]

It is equivalent to `T > 0` and `T^2 > m R`.

**Proof.** Suppose some coordinate `x_j <= 0`. Cauchy–Schwarz on the other `m` coordinates gives

\[
R\ge x_j^2+\frac{(T-x_j)^2}{m}\ge\frac{T^2}{m},
\]

because `T > 0` and `x_j <= 0`. This contradicts `T^2 > mR`. Therefore every `x_i > 0`, equivalently every `d_i > h`. This is a deterministic exact certificate, not a probabilistic inference from estimated moments.

The boundary is attained over the reals by

\[
(d_1,d_2,\ldots,d_n)=
\left(h,\frac{S-h}{n-1},\ldots,\frac{S-h}{n-1}\right).
\]

Here `d_1 = h` is expired and `D = 0`. Consequently equality cannot be changed to acceptance. In familiar mean/variance notation, with population variance `sigma^2 = Q/n - (S/n)^2`, this is the bound

\[
\min_i d_i\ge \mu-\sqrt{n-1}\,\sigma.
\]

The strict certificate requires its lower bound to exceed `h`. The guard `mu > h` is what makes squaring this inequality valid.

**The guard is essential.** For `n = 2`, deadlines `(0,0)`, and `h = 10`, one has `D = 200 > 0` although both deadlines are expired. The integer threshold test without the guard also accepts this example incorrectly.

## 3. Exact integer refinement

For any integer `t` and positive integer `m`, write the Euclidean division

\[
t=ma+b,\quad 0\le b<m,
\qquad G_m(t)=ma^2+b(2a+1).
\]

Then `G_m(t)` is the minimum of `sum_j y_j^2` over all integer `m`-tuples with sum `t`. A minimizing tuple has `m-b` entries equal to `a` and `b` entries equal to `a+1`.

**Balancing proof.** If two entries satisfy `u-v >= 2`, replace them by `(u-1,v+1)`. The sum is unchanged and the square sum decreases by `2(u-v-1) > 0`. An integer minimizer must therefore have all entries differing by at most one; the prescribed sum fixes the counts. A minimizer exists because the square sum is a nonnegative integer and at least one feasible tuple exists.

For `t >= 0`, `G_m(t)` is strictly increasing in `t`, since

\[
G_m(t+1)-G_m(t)=2\lfloor t/m\rfloor+1>0.
\]

If a centered deadline `x_j <= 0`, balancing the other coordinates gives

\[
R\ge x_j^2+G_m(T-x_j)\ge G_m(T),
\]

where `T > 0` ensures monotonicity applies. The bound is attained by taking `x_j = 0` and balancing the other `m` coordinates with sum `T`.

Thus the exact integer certificate is

\[
T>0,\qquad R<G_m(T).
\]

Returning to uncentered coordinates, let

\[
q=\left\lfloor\frac{S-h}{n-1}\right\rfloor,\qquad
r=(S-h)\bmod(n-1),\quad 0\le r<n-1.
\]

Then this is exactly the proposed condition

\[
\boxed{S>nh\quad\text{and}\quad
Q<h^2+(n-1)q^2+r(2q+1).}
\]

The minimum is attained by one entry `h`, `n-1-r` entries `q`, and `r` entries `q+1`. Consequently this threshold is sharp over unrestricted integer deadline vectors at a specified `n,S,h`.

### What “sharp” does and does not mean

It means that this is the **attained minimum Q among bad integer vectors with the specified n,S,h**. It is the strongest acceptance threshold of the form `Q < B(n,S,h)` justified by that minimization. It does not mean that every larger `Q` is realizable by a bad vector, or that the test is a complete decision procedure given a realizable `(n,S,Q)`.

For example, `n = 3`, `h = 0`, and `(1,1,5)` give `S = 7`, `Q = 27`, while the sharp threshold is `25`; the test is inconclusive. Nevertheless every integer vector with these exact moments is live. If a bad coordinate were `x <= -1`, then `Q >= x^2+(7-x)^2/2 >= 33`. If it were `x = 0`, the other coordinates would have sum `7` and square sum `27`, requiring product `11` and quadratic discriminant `5`, which is not an integer square. The only integer realizations are permutations of `(1,1,5)`.

If deadlines are additionally restricted to a bounded domain, validity of the sufficient certificate remains unchanged. The sharpness assertion must be qualified: the displayed minimizing tuple must belong to that domain. For a domain `[0,U]`, there cannot be a bad vector of sum `S > h+(n-1)U`; a threshold derived over all integers need not exploit such extra information.

## 4. No integer improvement when n <= 8; first possible gain at n = 9

Write `T = ma+b`, with `0 <= b < m`. Direct calculation gives

\[
G_m(T)-\frac{T^2}{m}=\frac{b(m-b)}{m}\le\frac m4.
\]

For every integer vector, `R` and `T` have the same parity because `x^2 = x (mod 2)`. Also `G_m(T) = T (mod 2)`. Therefore `R < G_m(T)` implies `R <= G_m(T)-2`.

If `m <= 7`, the gap `G_m(T)-T^2/m` is strictly below `2`. It follows that

\[
R<G_m(T)\ \Longrightarrow\ R\le G_m(T)-2<T^2/m.
\]

The converse is immediate because `G_m(T) >= T^2/m`. Thus on realizable integer moments the two tests coincide for `2 <= n <= 8`.

At `n = 9`, take `h = 0` and

\[
(d_i)=(1,1,1,1,1,1,2,2,2).
\]

Here `S = 12`, `Q = 18`, and the real discriminant is `12^2-8(18)=0`, so the real test is inconclusive. The integer threshold is `G_8(12)=20`, so the integer test certifies that all deadlines are live. Every coordinate is indeed positive. This is a small exact boundary example, not a claim of mathematical novelty.

## 5. An exact collision prevents a complete moment-only classifier

At `h = 2`, compare

\[
A=(3,3,6),\qquad B=(2,5,5).
\]

Both have `n = 3`, `S = 12`, and `Q = 54`. All entries of `A` are live, while `B` has an expired entry. Therefore any decision function whose only input is `(n,S,Q,h)` receives exactly the same input for these two pages. It cannot return the correct exact yes/no answer for both.

This is an unconditional information limitation of that particular summary. It does not rule out other summaries, additional layout invariants, later access to records, or a safe three-way procedure that returns “certified live” on some inputs and scans when inconclusive. A zero-error randomized summary-only yes/no classifier faces the same indistinguishability because its input distribution is identical on the two witnesses.

## 6. Mapping conditions for an eventual implementation

No implementation has been reviewed. The following are necessary conditions for transferring these mathematical statements into a correct engine:

- `n,S,Q` must describe exactly the same logical record set, at a consistent snapshot. A torn multiword update can produce moments belonging to no page; the proof would then not apply.
- The actual engine's expiration comparison must match `d <= h`. Timestamp wrapping, time conversion, infinities, and sentinel values are not covered by ordinary integer algebra. Count and summarize finite deadlines separately if another class has different semantics.
- Arithmetic must be exact with proven bounds or checked failure leading to an existing correct path. Even though a single `u64` square fits in `u128`, their sum need not. Centering reduces magnitudes for suitable data but does not establish a universal overflow bound.
- Euclidean division is required in the uncentered integer formula when `S-h` can be negative. Rust's ordinary signed `/` truncates toward zero; `div_euclid` and `rem_euclid`, or a proved nonnegative centered formulation, are appropriate.
- An insertion can update moments by adding the deadline and its square. A deletion or replacement needs the old deadline to subtract its contribution. Whether this adds a read, write, synchronization cost, or log cost is an engine question, not supplied by the inequality.
- An inconclusive certificate requires another correct mechanism. There are safe pages that remain inconclusive and moment collisions with different statuses; a worst-case algorithm can still scan every page. Constant arithmetic per summary does not imply fewer total machine operations or a favorable hardware crossover.

These are exact applicability requirements, not a proposal to add mechanisms before their costs are measured. The real theorem, integer balancing, and summary collision are suitable falsification tools for deciding whether a design is worth implementing.

## 7. Reproducible finite arithmetic audit

Files:

- `moment_audit.rs`: standalone standard-library Rust program; Edition 2024; no unsafe; deliberately small integer domain so every `i128` intermediate is bounded.
- `moment_audit_results.json`: the program's direct stdout, with all counters and boundary witnesses.

Compiler observed directly in this session:

```text
rustc 1.100.0 (0ef1bc386 2026-11-09)
commit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a
host: x86_64-unknown-linux-gnu
LLVM version: 23.1.5
```

Reproduction commands, from the directory containing the source:

```sh
/home/agent/.cargo/bin/rustc +1.100.0 --edition=2024 -O moment_audit.rs -o moment_audit
./moment_audit > moment_audit_results.json
```

The audit enumerates all sorted vectors of length `2..8` over `-2..6`, with thresholds `-2..5`. Sorting removes permutation duplicates without changing any predicate under test. It visited `24,300` vectors and `107,590` cases satisfying the mean guard. Each guarded case checked soundness of both tests, the attaining integer minimizer, translation invariance, and equality of real/integer acceptance for this size range. It found `11,088` acceptances for each test, zero false acceptances, and zero disagreements. All `107,590` explicit minimizing vectors attained the predicted threshold. Separate assertions check every relevant residue for the `n <= 8` gap argument, the `n = 9` improvement witness, the collision, the omitted-guard counterexample, and all three ordered integer realizations of the incomplete-classifier example.

Compilation and execution both returned exit status `0`. This is finite arithmetic verification supporting the written proof. It is not an exhaustive proof for arbitrary inputs, a Lean kernel replay, a storage-correctness test, a formal performance experiment, or a novelty assessment. No timings are reported or interpreted.

## 8. Mathematical provenance and verification limits

The real extremal inequality is established prior mathematics. Original papers inspected:

1. Paul A. Samuelson, **How Deviant Can You Be?**, *Journal of the American Statistical Association* 63(324), 1968, pp. 1522–1525. DOI [10.1080/01621459.1968.10480944](https://www.tandfonline.com/doi/abs/10.1080/01621459.1968.10480944). [Full original PDF](https://gwern.net/doc/statistics/probability/1968-samuelson.pdf). The extremal construction bunches all but one coordinate together.
2. Agnieszka Goroncy and Tomasz Rychlik, **How deviant can you be? The complete solution**, *Mathematical Inequalities & Applications* 9(4), 2006, pp. 633–647. [Full original PDF](https://files.ele-math.com/articles/mia-09-57.pdf). It explicitly states the population-variance normalization and the sharp extremal standardized deviation `sqrt(n-1)`; it also documents earlier literature, so no priority claim is made for the conventional name.

The integer balancing argument and parity/collision deductions are supplied completely above; no unsupported attribution to a recent breakthrough is needed. Their independent derivation here establishes a local correctness review, not global originality. No Lean proof of these general statements was compiled in this audit. The separate source survey reads original 2026 proof constructions and Lean declarations, records their assumptions and current verification limits, and does not turn those claims into performance premises.

Research disposition: **mathematically valid sufficient certificates with explicit limits; established real inequality; elementary integer refinement; no demonstrated storage benefit; no new engine novelty claimed.**
