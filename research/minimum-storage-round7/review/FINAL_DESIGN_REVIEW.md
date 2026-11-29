# Final design review

Scope: design conclusions in `REPORT.zh_CN.md`, the completed `HANDOFF_TO_F.md`
and final `RESUME.md`, checked against the control source, actual-ELF review and
stated measurement contracts. Numeric tables have
separate independent recomputation receipts. Reviewer authored the controls but
not the parent report/harness; this is internal cross-review, not external
certification. No experiment was rerun and no measured source was modified.

## Accepted conclusions

- Retaining Baseline's existing `HashTable<Record<K,V>>` is justified by the
  complete-path reversals. The report does not prescribe a new container,
  runtime selector or universal short/long-Key threshold.
- Resident-hash reuse, full-hash filtering and record footprint are correctly
  separated. Saving resident rehash calls does not remove fresh-query hashing,
  exact identity checks or lifetime obligations. Logical Hasher-input bytes
  are not presented as memory-bus traffic.
- The 16-byte SIMD group explanation matches the selected hashbrown source and
  inspected native ELF. No cache-miss, coherence or retired-instruction count
  is inferred from elapsed time. A wider record copy is not a wider probe group.
- Native non-Clone ownership is correctly separated from permanent address
  stability. Vec/String headers can move without copying their owned payload.
  The Box comparison includes allocation/retention tradeoffs and does not
  impose a universal boxed/inline storage rule.
- Lazy structural change preserves the existing Baseline contract. The report
  charges later churn/resize costs and does not relabel deferred work as work
  eliminated across an entire lifecycle.
- The six-predicate filter is retained only as a research candidate. Mixed
  workloads, transactions, CPU, allocation parity and P99.9 reversals all enter
  the adoption decision; a negative-query improvement does not win the default.
- Store callbacks, exact TTL, collision resolution, borrow protection and
  retirement order remain part of F's proposed minimal scheme. Read-only
  prepared queries do not become stale bucket handles or a global cache.

## Follow-up verification

The requested precision correction is present: §3 limits the merged timed-lookup
machine-code statement to the inspected Fold / Bytes<256,true> / Owned case.
The added complete-access-path table separates query hashing, shard admission,
control scanning, exact Key verification and native Value access. Its statements
about pointer dependency, possible overlap and a 16-byte load crossing a 64-byte
line are appropriately conditional; no physical cache-miss count is inferred.

`HANDOFF_TO_F.md` preserves the existing Baseline rather than mechanically
merging a new engine or the six-predicate patch. It carries forward the full
ownership/TTL/transaction contract, paid growth/retention lifecycle and required
multi-core/durability/comparable-interface gate. It explicitly does not claim
superiority over Kevy, Redis or Valkey.

`RESUME.md` preserves exact measured/public-source identities, completed-matrix
status, all reversals, evidence restoration instructions and the remaining
hardware boundary. It does not turn completed runs into pending tasks or replace
the historical measurement source with a later documentation commit.

The final portability clarification was also reviewed: the C2 audit accepts an
optional original ELF via `--binary` and requires `--output`. Without original
ELF it explicitly records `binary_verified: false`; the saved acceptance receipt
records true. The recovery command and explanation match the audit parser and
do not blur evidence verification with unavailable executable verification.

The final provenance correction was independently checked against both Git
commit payloads: parent and source tree match, the original serialized commit
hashes to the recorded measured source, and message content differs only in
terminal newline bytes. REPORT/RESUME/SOURCE_MAPPING now describe that difference
in addition to author/committer metadata, without changing measurement identity.

## Decision

Accepted. No remaining design or interpretation blocker was found in the three
bound documents. This accepts the minimal-preservation research conclusion;
it does not authorize a production merge or establish the project-wide
performance goal. No measured source changes or new experiments were needed.

## Reviewed document SHA-256

These hashes bind the exact final text reviewed. Any later document edit needs
an updated check before carrying this receipt forward.

| File | SHA-256 |
|---|---|
| `REPORT.zh_CN.md` | `f0fd3c5d32b544dcf1ec9c680e67e9406d19864c8cbfb1bd05108f2df05c4505` |
| `HANDOFF_TO_F.md` | `5f58a126eacd2f88f84482e846f04d6766c7ddccf00df63683f9f449f354d62d` |
| `RESUME.md` | `3ee38ab66f95b272d7350f367b6e5661a6730cd92f5178ba3a6ef660c27703a1` |
