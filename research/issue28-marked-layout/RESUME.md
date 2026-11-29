# Recovery entry

Branch: `research/issue28-marked-layout-20261129`.
Parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Current exact checkpoint: see the latest status in Issue 28 (avoid a circular
self-hash in this file).

## Stage CP4: full prototype comparison passed; weighted checker saved

The isolated branch, contract, hypotheses, fixed input hashes and parent
marked-Graver reproduction are saved. The independent exact oracle and
Rust prototype agree on all **10,937** primary requests: **8,673** admitted
and **2,264** infeasible. Full keys, non-Clone payload addresses, destructor
counts, sharp q=1..8 families and sustained named updates are checked.
`results/primary-manifest.json` binds the exact source and result hashes.

The extension comparison passed all **7,909** further exact cases for
nonsaturated grow and named class changes: **7,266** admitted / **643**
infeasible. Combined primary+extension total: **18,846**, all matching the
independent exact optimum. The Rust verifier checks the named record's new
class and all other records' unchanged classes. Removing dominated vacancy
exchange probes also passed the primary corpus again; the q=3 scaling
control now uses 13 bucket reads instead of16, with the same 33 mask tests.

Next step: run the saved `verification/verify_weighted.py` with a120-second
process budget, then finish the integrated report and final source/result
bindings. No broader performance matrix or original researcher rerun is
needed. Preserve any weighted counterexample rather than weakening the claim.

Next executable actions:

1. Read `CONTRACT.md` and `HYPOTHESES.md`.
2. Review `theory/identity.md`, `theory/discovery.md`, and
   `verification/review.md`; inspect the independent checker.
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

New bounded commands, from repository root (TSV is reproducible scratch and
is not committed as a large result file):

```bash
timeout 120s python3 research/issue28-marked-layout/verification/verify_exact_layout.py \
  --vectors /tmp/issue28-oracle.tsv \
  --out research/issue28-marked-layout/results/exact-oracle.json
cd research/issue28-marked-layout/prototype
cargo +1.100.0 fmt --check
timeout 120s cargo +1.100.0 build --release
timeout 120s target/release/issue28-marked-layout /tmp/issue28-oracle.tsv
timeout 120s python3 ../verification/verify_extensions.py \
  --vectors /tmp/issue28-extensions.tsv --out ../results/extensions-oracle.json
timeout 120s target/release/issue28-marked-layout /tmp/issue28-extensions.tsv
timeout 120s python3 ../verification/verify_weighted.py \
  --out ../results/weighted-oracle.json
```

The initial source compiled and passed. Record any further compilation
error or mathematical counterexample instead of silently discarding
it. The Rust runner compares every TSV admission and minimum movement with
native full-key/payload identity, address and destructor-count checks; it
also exercises sustained named updates/deletes and index maintenance.

Do not copy the other research workspaces or fetch their live conclusions.
