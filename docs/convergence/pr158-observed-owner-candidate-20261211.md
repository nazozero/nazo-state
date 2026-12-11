# Session A: migrated direct-command observation candidate

Status: **prepared source only; not compiled, runtime-tested or accepted**.
No Rust build, service, performance run, CI dispatch, remote publication or PR
comment was performed during this migration.

- Integrated migration base: `5e8c32034265a12b35a156f99495fdf901088594`.
- Integrated tree: `b8075183b5b20546d1d93374c7363a1d9ecf60c0`.
- Local common-test parent: `4ce99ce4dab77ecd8e1d2d3632fba98d3859d38b`.
- Original common oracle: `fb8046c03bbccb39534c0b599b6ba636a10496c2`.
- Original production candidate: `de48a75a5ae1ec53a6de3733eb6cce68838071e2`.

The original owner and diagnostics-family assertion files are byte-identical.
One separate controlled Engine::get io::Err test closes the previously explicit
backend-error gap. It is common to both arms and remains enabled without Lua,
Search or replication. The old success/RESP-error/callback-unwind assertions are
not weakened or replaced. The common test adapter intentionally invokes ordinary
entry on the parent and the borrowed-owner entry on the candidate.

The original four-file production patch applied cleanly without semantic or cfg
changes. The complete execute_inner suffix remains byte-identical to the new
common parent. A live private non-Copy proof is lent only from the actual caller
Probe and immediately consumed by its direct fallback. Child and ordinary entry,
location updates, finish-time observers and error/unwind completion policies are
preserved. No benefit is claimed from source inspection.

The source manifest was rebuilt from the complete Git index, including sparse
paths; present files were checked against their indexed bytes. This does not
pretend that a sparse working tree is a complete checkout. The research-branch exact-source
full/no-Lua/minimal gate and its actual-test/feature evidence contract live in
`tools/research/pr158_observed_owner/`. The unexecuted pair is now on the published capability integration with the
feature-neutral expiry fixtures and the inherited embedded/TCP EXEC expectation
correction for builds without Lua. The earlier 1428 pair remains preserved as
provenance; its CI observations do not establish a pass for this pair. Root
will review and publish it, verify the remote tree identities, then schedule
isolated runners with the ordinary test profile. No runner was scheduled here.

The push-capable gate requires a separate root-published frozen-pair JSON with
actual remote commit IDs and independently checked tree IDs. The original oracle
is checked by fixed file hashes rather than fetching local historical commits.
The frozen file remains not-frozen; no runner is scheduled by this preparation.
