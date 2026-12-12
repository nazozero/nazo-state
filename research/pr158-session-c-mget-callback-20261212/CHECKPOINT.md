# C: MGET callback candidate, 2026-12-12

- Parent: `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`.
- Branch: `research/pr158-session-c-mget-callback-20261212`.
- Candidate: forward Adapter::native_read_many's FnOnce and R directly;
  delete its unused BatchReader alias. All other adapters, storage guards,
  Args, runtime, owner, protocol and persistence paths remain unchanged.
- Boundary: ordinary MGET and mixed workloads containing it. GET and
  three-argument SET bypass this adapter; it does not explain their regression.
- Status: uncompiled, unmeasured candidate. No adoption claim.
- Checks: diff and rustfmt passed.
- Risk: propagation of callback types can increase monomorphization, code
  size and default-build memory; ThinLTO may already remove the old erasure.
- Duplicate check: all 511 locally reachable commit messages and 40 recent
  commands.rs path commits; no same deletion found. 7d5e0d3f added the bridge;
  ed9d1444 changes RESP capacity only. Unpushed work is outside this check.
- Pending reuse: adapter_tests::{indexed_and_unindexed_replies,
  transactions_and_noncopy_outputs_survive};
  engine_tests::mget_serializes_one_snapshot_in_argument_order;
  byte_memory::tests::multiple_keys_are_visible_as_one_revision_including_duplicates.
- Next: default full build and existing correctness
  gates, then isolated balanced AA/AB for GET/SET/MGET/mixed P1/P16 with CPU,
  P99 and RSS. Preserve counterexamples; A owns integration.
