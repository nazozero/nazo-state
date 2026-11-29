# Normal transaction unlock-order control — admitted diagnostic

**The complete engine, normal three-control harness and 15 tiny correctness
smokes passed admission. No formal panel has been executed by this author.**
The successful build/test/smoke window held the shared advisory lock from
2026-11-29T17:29:22.354277Z to 17:30:50.139058Z. The original failed format check
and its authorized format-only revision remain preserved in `validation/`.
The production root source, original round-8 harness and original formal ELF
files remain byte-for-byte unchanged.

The question was already proposed in round-7 P's `minimum-coordination/review/PRIOR_ART.md`.
Its current source/ELF basis, scope, counterexample and attribution limits are
reviewed in [UNLOCK_ORDER_HYPOTHESIS.md](../audit/UNLOCK_ORDER_HYPOTHESIS.md).
This directory contains a diagnostic control, not an adoption decision.

## Three complete Store controls in one ELF

| Harness backend | Source | Identity and purpose |
|---|---|---|
| `baseline` | `harness/src/baseline.rs` | Complete F7 `ac8f724` Store; SHA-256 `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9`. |
| `retirement` | `harness/src/retirement.rs` | Complete retirement Store at `68c0777e`; SHA-256 `df582df8ad5d5e9d7067ce7f709736d3406cef93131e7239bc74002b01f9613b`. |
| `candidate` | `engine/src/store.rs` | Same retirement Store with reverse release at both normal success exits; SHA-256 `6780fea4f099b91fabbf5dbc486741b60f6d93d0ff43d22ef4549493feb56468`. |

The candidate's only Store changes are the all-Keep return and the post-publication
guard release: iterate `locked.into_iter().rev()` and drop each guard. Error and
panic cleanup keep the prior Vec RAII behavior. There is no new guard wrapper,
lock, protocol, production mode, callback retry or native payload representation.
The exact 6-addition/1-deletion production diff is
[reverse-normal-release.patch](reverse-normal-release.patch).

`engine/` copies the full root crate, including its optional persistence modules,
features, lockfile and existing tests. Only `engine/src/store.rs` differs from the
copied production source. This makes the actual library boundary explicit without
reading a mutable root module at build time.

The new harness copies the original execution, trace, oracle, metrics, native
payloads, optional census and phases logic. Its manifest only redirects
`nazo-state` to `../engine`. Its main source only adds a `retirement` module,
Native/Bytes implementations and dispatch arms, recorded in
[harness-three-controls.patch](harness-three-controls.patch). The new main hash is
`f8262250cde5da0e6a238edba1ec68ea4e9be2740bf3ce69a507fc0d215f50dc`.
Original main/source hashes and all copied inputs are in
[SOURCE_BINDING.json](SOURCE_BINDING.json).

The copied binary/package names intentionally stay the same. The isolated build
reused the author-owned target directory and saved its output as
`bin/bench-unlock-order-normal`, SHA-256
`be5755e312870405415326c950c9d607d2e842163403372cbb7bddfcd89dfb81`.
The original normal and phases ELF files were not replaced. The normal binary
has harness features `[]`; the complete engine was separately tested with all
features, including persistence. Exact input hashes, commands, toolchain, lock
window and tiny smoke receipts are in [validation/BUILD.json](validation/BUILD.json)
and [validation/BUILD_TEST_RECEIPT.json](validation/BUILD_TEST_RECEIPT.json).

The assembly review in [validation/ELF_REVIEW.md](validation/ELF_REVIEW.md)
confirms reverse release on both normal candidate exits and the existing order
of guard/container release before retired native Vec frees. This is author
admission and static machine-code review, not an independent replication or a
performance result.

## Comparisons and completion gates

- `candidate / retirement` answers the reverse-release increment.
- `retirement / baseline` answers the retirement increment inside this new ELF.
- `candidate / baseline` directly measures the combined effect versus F7.

Both denominator and numerator must come from the same new frozen experiment.
The original round-8 ELF/campaign remains separate; no cross-ELF speedup products
are valid substitutes. All adverse controls and repetitions are retained.

The limited panel is eight native transaction conditions covering hot
pure writes, same-key and same-pair-of-shards mixes, uniform/disjoint routing,
transactional churn and 4096-byte inline native values. The parent owns the exact
counts, order and source binding in `PLAN.json`. [TEST_PLAN.md](TEST_PLAN.md) defines the correctness gates and
the minimum role sample arithmetic. No performance claim follows from source
preparation or from the older static ELF.
