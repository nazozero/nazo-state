# F receiver source compatibility

## Result

The baseline-to-candidate three-file patch applies without modification to the
latest fixed F8 source, `cb6b816923bd6f074599e7eda7afed3dea2df7d5`.
`src/store.rs`, `src/lib.rs`, every F test, and all extracted build files remain
byte-identical. F/P's durable rejected-value destruction fix remains intact.

This is an actual isolated source application and byte comparison. No compilation,
correctness execution or performance measurement was performed for this receiver
as part of this review. It does not establish an adoption recommendation.

## Fixed inputs

- F's [current fixed issue checkpoint](https://github.com/nazozero/nazo-state/issues/42)
  names `cb6b816923bd6f074599e7eda7afed3dea2df7d5`, branch
  `research/42-complete-engine-round8`, draft PR #52. An independent `git ls-remote`
  read and branch fetch resolved that branch to the same commit.
- Original persistence baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
- Prior persistence candidate: `fea801e0e62a8936300f9520768d37836c7986ab`.
- P8's separately published candidate: `59527a8b240287a2d679ae6d805c5463b75e9806`,
  [six-line normal reverse-release patch](https://github.com/nazozero/nazo-state/blob/59527a8b240287a2d679ae6d805c5463b75e9806/research/33-full-engine-round8/candidates/f8-normal-reverse-release.patch).

The current candidate was captured as working-tree bytes, with a before/after hash
check to reject a concurrent production edit during patch generation:

| File | SHA-256 |
|---|---|
| `src/commit.rs` | `28858f7bc637cfcec894a38ac54fdecc7d6c0a2df76400ba9b07563180ce7734` |
| `src/durable.rs` | `e9f1272577bf51632b3d83c2b4901210d8afca4a3082fcd6971b81e682b92a9c` |
| `src/journal.rs` | `2fcb2240b0d9350938bb1ef9460d9d6214e9547158b8368883bd5adfdb0316b9` |

Changes to any of these files require refreshing this review rather than reusing
the source-compatibility result for a different candidate.

## Actual isolated application

The exact F source was extracted by `git archive`, restricted to `src`, `tests`,
`Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, and `README.md`. All application
work was confined to `/workspace/scratch/f1f58d1caba0/f-receiver`; the F branch,
production worktree and main were not checked out or edited.

| Application | Result |
|---|---|
| Prior → current increment applied directly to unmodified F | Rejected at `src/journal.rs`, as expected: F has not adopted the prior writev source |
| Baseline → current patch applied directly to unmodified F | `git apply --check` and actual `git apply` both pass |
| Baseline → prior, followed by prior → current, applied to F | Both checks and actual applications pass |
| Direct result versus two-step result | Every extracted file byte-identical |
| P8 patch → current persistence patch versus persistence patch → P8 patch | Both sequences apply; every extracted file byte-identical |

The root task can use these exact patches already materialized in that isolated
directory:

| Filename | SHA-256 |
|---|---|
| `baseline-to-current.patch` | `a848bcda3f2b6e28d328ed21c646e0b0f9ac45aaa6a27912b88e2755c2c58543` |
| `prior-to-current.patch` | `e7b12de12b342007917a8f4d8c2d3747c12831cdcac38d397c793dbfc8016b24` |
| `baseline-to-prior.patch` | `0c6a031c842116adf461bdb79730d7a202b7a56be38e36c13075bd0120f88cbc` |
| `p8-normal-reverse-release.patch` | `b431dde9641ff46c6c1339f9dd7a31198d115797cdd1f9d0ec4d48fbefa11945` |

Use the baseline-to-current patch for the fixed F receiver. The prior-to-current
increment is valid only when the receiver already has the complete prior patch.
No entire-file replacement of F's durable source is needed.

`SOURCE_RECEIPT.json` in the isolated directory retains the exact command results,
patch identities, source hashes and byte-preservation checks. The `direct`
subdirectory is available for a later receiver build/test gate; its tests have
not been run in this source-only review.

## Preserved F/P behavior

The only changed receiver files are `src/commit.rs`, `src/durable.rs` and
`src/journal.rs`. `src/commit.rs` and `src/journal.rs` match the captured candidate exactly; F's
durable source retains its own rejected-value fix:
the occupied-key path returns `Some(value)` through the callback result, then
evaluates `.map(|unused| unused.is_none())` outside the shard lock.

The following are byte-identical to the fixed F archive after direct application:

- `src/store.rs` and `src/lib.rs`; in particular, F's transaction-location reuse,
  atomic TTL summary and transaction retirement changes are not replaced.
- `tests/round7_durable_rejected_drop.rs`, `tests/round7_rejected_candidate_drop.rs`
  and `tests/round8_transaction_retirement.rs`.
- `tests/crash.rs`, `tests/state.rs`, `tests/linearizability.rs` and
  `tests/persistence.rs`.
- `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` and `README.md`.

The unchanged F store SHA-256 is
`7ecb5f31a1a41a1d499376f44565f7d2b3cb8e3f1e8e39b1e11be01259f00aae`.
The optional P8 application-order check demonstrates source compatibility only;
P8's own non-adoption boundary and its adverse workload results still apply.
