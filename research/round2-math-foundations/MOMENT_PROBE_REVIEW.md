# Independent review: moment-only deadline query lower bound

Reviewer: the separate source-audit agent, 2026-11-29. Reviewed only the model and argument supplied by the root researcher. No other Nazo-State researcher candidates or implementations were read. This is a mathematical review; no Rust implementation or benchmark was examined.

## Verdict

**The stated deterministic lower bound is correct under an explicitly static, fixed-slot query model.** On the all-B input an exact terminating algorithm must inspect at least floor(n/3) distinct resident deadline slots. The same bound holds almost surely, and hence in expectation, for a zero-error randomized algorithm that terminates almost surely on every admissible input.

The result is an elementary indistinguishability argument. It is suitable as a scoped rejection of a universal shortcut based only on population, the first two power sums, and a stale minimum. It is not an originality claim, a lower bound for arbitrary summaries, or a lower bound for a state engine that maintains additional information.

## 1. State the model before the claim

At the start of a query the input consists of n fixed, labelled resident slots with deadlines d_i, together with the visible summary

    (n, S = sum_i d_i, Q = sum_i d_i^2, origin = 1, stale_min = 1).

The task is to decide exactly whether there exists i with d_i <= h, for h = 1. Use this inclusive expiry convention explicitly. If the API instead uses d_i < h, choose a horizon strictly between 1 and 2, or scale all deadlines by two and choose h = 3.

One resident probe reveals one selected d_i. Query control may adapt to all prior probes and perform arbitrary computation on known information. No other mutable state may encode the update history, the deadline distribution, or the answer. Fixed immutable labels and immutable auxiliary data are harmless if identical across the compared histories. The input is quiescent during the query.

In particular:

- "Stale minimum" means a historical lower bound that stays 1 in both states, **not the actual current minimum**.
- The updater's previous arguments and intermediate summary values are not available as an additional retained transcript at query time.
- The representation does not rearrange slots or encode history in a permutation, pointer topology, resident payload, cached flag, per-slot generation difference, or extra index.
- There is no previously paid query-time preprocessing whose retained result supplies information outside this summary. If preprocessing probes are part of this query, count them.
- The cost is examined **deadline fields**, not CPU instructions, cache lines, cycles, or memory-bus transactions. SIMD or a wide memory access can reveal several fields at once.

The model deliberately grants exact S and Q. The collision also survives modular storage of the sums, but machine overflow does not need to enter this proof.

## 2. Arithmetic and reachability check

| Quantity | A = [1, 4, 4] | B = [2, 2, 5] |
|---|---:|---:|
| Population | 3 | 3 |
| S | 9 | 9 |
| Q | 33 | 33 |
| Sum of offsets from origin 1 | 6 | 6 |
| Sum of squared offsets from origin 1 | 18 | 18 |
| Actual minimum | 1 | 2 |
| Historical/stale minimum | 1 | 1 |
| Number due at h = 1 | 1 | 0 |

Starting with [1,1,1] at logical time 0, assign each labelled slot once to its final value before the query. Both histories contain three assignments, and every deadline is nondecreasing. A's first assignment is a no-op. Thus the promised construction is reachable under **nondecreasing** extensions with no-op assignments allowed.

Do not call these strict extensions. If a separate theorem is desired for strictly increasing assignments, keep the initial [1,1,1], use A' = [2,5,5] and B' = [3,3,6], and query at h = 2. Every assignment is then strictly increasing; both final blocks have S = 12 and Q = 54, common origin/stale minimum 1, and different answers at the inclusive horizon. This is just a shift of the final collision, with a restated query horizon. The current nondecreasing model needs no repair.

Equal update count does not mean identical update arguments. It ensures that an explicit total-assignment counter would not distinguish the states. The model must still forbid a retained copy or summary of the differing arguments beyond S and Q.

For n >= 3 let g = floor(n/3) and r = n - 3g. Form g blocks and append r fixed slots of deadline D > 5. The all-B state has summary

    n, S = 9g + rD, Q = 33g + rD^2.

Replacing any one B block by A preserves it. Padding is identical in every history. Either leave padding unassigned or give it the same no-op assignments in all histories; update counts remain equal. For n < 3 the bound is vacuous.

## 3. Deterministic adaptive proof

Let X be the array with every block equal to B and identical padding. Suppose an exact algorithm terminates on X having made fewer than g resident probes. It has then probed fewer than g distinct blocks, so at least one entire block j was not inspected. Let X_j replace that block by A.

The initial visible summary is identical on X and X_j. Every slot inspected in the execution on X lies outside block j and has the same value on X_j. Induct on the execution steps: equal current knowledge produces the same next action; each next probe returns the same value; therefore the entire transcript, termination step, and output are identical. This induction handles adaptive probe selection; the modified block is not assumed to remain unqueried without justification.

The correct answer on X is false, while the correct answer on X_j is true. An identical answer is incorrect on one of them. Contradiction.

More strongly, **every terminating correct execution on X must hit every block**. Therefore at least g distinct deadline fields, and at least g field-probe events, are required on this single all-B input. Repeatedly probing a previously inspected field cannot improve the lower bound.

The proof does not establish that all three fields of each block must be read, or that g probes suffice for the unrestricted input class. It establishes only the required lower bound.

## 4. Zero-error randomization

A valid optional statement is:

> If the query is randomized, has zero error on every admissible input, and terminates almost surely on every admissible input, then on X it probes at least g distinct deadline slots almost surely. Consequently its expected number of probes on X is at least g.

Proof: couple executions on X and X_j using the same infinite random tape. Let E_j be the event that the run on X terminates with the correct false answer without probing block j. On E_j the transcript argument makes the run on X_j terminate with the same false answer, which is incorrect. Zero error on the **fixed** input X_j implies Pr(E_j) = 0. There are only g such events, so the probability of their union is zero. Correctness and almost-sure termination on X eliminate the remaining exceptional outcomes.

This avoids the invalid inference that fixing a random tape automatically yields a correct deterministic algorithm on every possible input. The finite family of g alternatives is sufficient. Under the stronger convention that a Las Vegas algorithm never returns a wrong answer for any tape, the conclusion holds for every terminating tape; the almost-sure statement is the safer general wording.

Do not state this as a bounded-error randomized result without a separate argument. No such result is needed for the intended rejection.

## 5. Scope exclusions that belong beside the theorem

The argument permits the conclusion:

> Keeping only population, the first two power sums and a stale lower bound cannot guarantee a sublinear exact emptiness-of-expired-records query in this fixed-slot model, even after nondecreasing deadline extensions.

It does **not** permit any of the following:

- "Every TTL structure requires a scan." Maintaining an actual minimum, a priority index, or even one exact answer bit for this fixed horizon changes the information model.
- "Every constant-size summary requires linear probes." An exact current minimum is a constant-size counterexample for this Boolean query; its update cost is a separate problem.
- "Moments are useless." They can provide sound sufficient conditions or fast paths on particular distributions, while falling back on ambiguous cases.
- "The original A/B pair defeats any number of moments." Their third moments differ: 129 versus 141.
- "This proves a time/space tradeoff for updates, transactions, persistence, or concurrency." None of those costs is modeled here.
- "This is a hardware latency lower bound." Packing, cache locality and SIMD require a different unit of analysis.

The deadline domain must contain the construction's values. A tiny restricted domain can change the result: with only three possible deadlines, population plus two independent power sums can identify all three multiplicities. No unrestricted-domain conclusion should be applied to such a different promise.

## 6. Optional higher-moment appendix

**Recommendation:** include only as a short classical extension if the project wants to reject the reply "store another fixed few power moments." Keep the three-slot construction as the main argument because it gives the stronger constant for two moments and is easier to audit. Attribute the extension to the classical Prouhet–Thue–Morse construction, not to this research.

For fixed k >= 0, partition 0,...,2^(k+1)-1 by parity of the number of binary ones. The two parts each contain 2^k integers and have equal power sums for degrees 0 through k. This is Prouhet's classical construction; an author-hosted account is Allouche and Shallit, *The ubiquitous Prouhet–Thue–Morse sequence*, Section 5.1, Theorem 6: https://cs.uwaterloo.ca/~shallit/Papers/ubiq15.pdf (read in this review).

Shift both parts by 1. The even-parity part contains deadline 1; the odd-parity part has minimum 2. Binomial expansion preserves equality of all moments through k. Each part becomes a block of **2^k slots**, not 2^(k+1) slots: the latter is the union's size. Initial all-1 blocks reach either endpoint by nondecreasing assignments with equal assignment count and common stale minimum 1. Applying the same proof yields floor(n/2^k) probes on the all-odd-parity-block input.

The result is Omega(n) for each fixed k, with a k-dependent constant and a sufficiently large deadline domain. It says nothing comparable if k grows with n; it also does not cover arbitrary additional summaries. For k = 2 the shifted sets are [1,4,6,7] and [2,3,5,8], giving n/4 rather than the main construction's n/3.

An elementary verification of the moment identity uses the signed generating polynomial

    F(z) = product_{j=0}^k (1 - z^(2^j))
         = sum_{m=0}^{2^(k+1)-1} (-1)^popcount(m) z^m.

It has a zero of multiplicity k+1 at z=1. Applying (z d/dz)^r and evaluating at 1 gives zero for r <= k, exactly the signed r-th power sum. This is a restatement of the known construction, not a new theorem of Nazo-State.

## Final review disposition

**Accept the scoped lemma after making the query-time information model, inclusive expiry predicate, and field-probe cost unit explicit.** The construction and floor(n/3) constant are correct. Add the zero-error result only with the almost-sure termination/correctness wording above. The higher-moment extension is mathematically valid with block size 2^k, but optional; its classical provenance should be prominent.

