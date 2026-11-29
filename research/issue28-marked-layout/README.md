# Exact identity, marked moves, and dynamic discovery

Research for [Issue #28](https://github.com/nazozero/nazo-state/issues/28).
Fixed parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Independent branch: `research/issue28-marked-layout-20261129`.
Rust **1.100.0**, Edition **2024**.

This work constructs an exact-record lift of fixed-class integer layouts,
proves a conformal moved-identity-set inclusion theorem, and connects it to
minimum movement and a charged dynamic witness finder. A typed-cell
specialization supplies explicit primitive marked witnesses and a safe Rust
prototype. It is a scoped sequential research construction, not a claim of
worldwide priority, arbitrary-key indexing, or a complete state engine.

## Read and reproduce

| Entry | Content |
|---|---|
| [Chinese research report](REPORT.zh_CN.md) | Results, meaning, limits and next mathematical problem |
| [Identity proofs](theory/identity.md) | Exact decoration, minimum donor formula, mover-set inclusion, dynamic capacity, explicit marked paths, lower boundaries |
| [Discovery proofs](theory/discovery.md) | Sharp k+e representatives, finite catalogue, charged indexes, optimal cost conditions, state-quotient counts |
| [Concrete algorithm](theory/TYPED_INDEX.md) | All prototype operations, admission, minimum movements, bucket index and actual costs |
| [Independent review](verification/review.md) | Coupled markers, independent proofs, finite oracle scopes and skeptical review |
| [Primary sources](theory/sources.md) | Graver/matching prior-art boundary, including existing dynamic sparse-IP work |
| [Verification](VERIFY.md) | Portable bounded commands and source/result bindings |
| [Recovery](RESUME.md) | Latest stage, next exact action and unfinished gates |
| [Failures and controls](FAILURES.md) | Preserved counterexamples, limits and corrections |

## Evidence

The independent exact-token oracle and Rust implementation agree on
**18,846** requests: **15,939** admitted and **2,907** infeasible. The oracle
enumerates distinct identities' target assignments, not just class counts.
Checks include full keys, non-Clone payload addresses, exactly-once drops,
admission, globally minimum unweighted old-record movements, sustained named
operations, and a sharp q=1..8 family. The finite comparison covers the scopes
listed in the report; parameterized proofs are separate evidence.

A separate Python checker performs **29,994** nonnegative weighted-optimum
comparisons and classifies **1,298** distinct augmented vectors with a
complete integer-amplitude conformal subvector test. It validates the conditional exact
weighted bridge and its retag/destination-cost countercontrols. The weighted
finder is proved and checked mathematically; it is not implemented in Rust.

Only compact receipts, source and commands are kept. The 18,846-case TSV
corpora are regenerated in scratch; no binaries or large raw matrices are
committed. No original researcher branch, active search, or engine code is
changed. The latest exact pushed SHA is maintained in Issue #28.
