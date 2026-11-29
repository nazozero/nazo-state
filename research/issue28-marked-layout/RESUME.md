# Recovery entry

Branch: `research/issue28-marked-layout-20261129`.
Parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Current exact checkpoint: see the latest status in Issue 28 (avoid a circular
self-hash in this file).

## Stage CP0

The isolated branch, contract, hypotheses, fixed input hashes and parent
marked-Graver reproduction are saved. New hypotheses are not yet accepted.

Next executable actions:

1. Read `CONTRACT.md` and `HYPOTHESES.md`.
2. Complete disjoint proofs and independent finite checker.
3. Run the independent checker with a 120-second process timeout; retain
   partial outputs and failures. No job may run without a bounded command and
   saved source. Poll output frequently enough to communicate progress.
4. Implement safe Rust typed-slot witness transport and exact identity tests,
   using `/home/agent/.cargo/bin/rustc +1.100.0 -Vv` to verify this environment.
   Portable builds use `cargo +1.100.0` from the prototype directory.
5. Save receipts, source/compiler bindings and proof limitations, then commit,
   push and update Issue 28 before the next larger operation.

Parent replay (fast, no performance measurement):

```bash
python3 research/cross-track-audit/sources/verify_marked_graver.py
```

Do not copy the other research workspaces or fetch their live conclusions.
