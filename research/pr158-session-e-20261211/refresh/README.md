# Session E: inherited Search refresh compilation boundary

## Exact source and scope

Base: `3207c15d75d926846fde6d3e368d4de81a4dca3d`.
Branch: `research/pr158-session-e-refresh-boundary-20261211`.
The only production change is Session A's recovered
`search-refresh-366d55.patch`, applied without implementation edits.

- Recovery commit: `6d75bbf7fca125e116bce124f4f10c1c24463a59`.
- Recovery path: `research/pr158-session-a/recovered-handoffs-20261211/search-refresh-366d55.patch`.
- Historical candidate: `366d55cb507a7c9cb336c586106126bf3a215440`.
- Patch SHA256: `d81064d5b0807dd9387e632472b974b0ad3c76469ef174765daf4dbedcad4bcd`.
- Resulting `src/native/search.rs` Git blob: `69ed2db95523efe9bccbb7e6fd53ca4687b6fafa`.

The patch keeps snapshot collection in the generic entry point and passes its
existing temporary data into one non-generic, non-inlined update helper. The
intended benefit is sharing the update body across snapshot-provider types.
One direct call on changed-shard refreshes and altered code layout are costs
that require measurement; this checkpoint claims no performance or size gain.

## Static lifetime, drop and error review

The batch contains owned maps, sets, keys and Arc-backed bytes, plus copied time
and shard metadata. It contains no borrowed source row, visitor or storage guard.
The snapshot call and borrowed visitor finish before the helper is invoked;
moving the containers introduces no additional per-row allocation or dispatch.
Their owned contents retain ordinary RAII cleanup on success and error.

The original single time sample and empty-shard return remain in the entry
point. Snapshot errors return before applying index mutations. Update errors
still clear `self.data` to its default before returning the error; calibration
updates and publication of the new stamps still occur only after successful
application. The extracted update body has 2,202 identical lexical tokens after
the `Pending` type rename and whitespace normalization, retaining strings and
comments. This is static review, not a runtime correctness result.

## Pending acceptance

Session A's **49/49 Search checks on the old candidate are historical only**.
The complete old logs and compiler artifacts did not survive the executor
reset. This independent current worktree has not been compiled, tested or
benchmarked. It still needs current-source module/service checks, actual ELF and
code-size evidence, and controlled native/embedded/TCP comparisons that perform
real indexed updates. Unchanged-index cache hits cannot establish refresh cost.
`tools/source_manifest.py freeze` and `check` provide source provenance only.
