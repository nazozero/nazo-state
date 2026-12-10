# PR #158 recovery checkpoint — 2026-12-11

This is an evidence checkpoint, not performance acceptance or completion.
Production source in this commit is unchanged from PR head
`bc757d4a46e3b15c71dc32c9a543515e5e43b6fa`; main is
`6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.

The preceding transient worktree and its unpublished binaries/raw performance
records disappeared. Historical summaries are not substituted for raw results.
The core series was recovered from remote Git object `22578001bc409a1d8f189623960640d0a091690d`
and replayed onto the current PR source. The retained patches independently
reconstruct that source even if temporary local commit objects disappear.

Actual new execution: original CI-profile main build completed and was checked
against real rustc arguments; this alone is not a functional/performance test.
Recovered core fixed-clock/all-feature library tests passed 172/254, each with
two pre-existing ignored tests. The independent permanent-overwrite candidate,
parented at core step 10, passed 172/246, each with two ignored tests. These gates
used O0 and do not establish release correctness or performance. Their smaller
all-feature count excludes step 11's additional search tests.

The A2 inactive-effect patch and identical parent oracle are SOURCE CANDIDATES:
they have not yet been compiled or measured. Its active-begin metadata-panic
boundary is a pre-existing, separately recorded correctness concern.

The current remote release CI compiled for about 60 minutes and was cancelled
without running release tests. Logs recorded no OOM events. A timeout is an
inference from the configured budget; cancellation itself is the observed fact.
Windows, macOS, normal correctness, and Redis workflow observations are scoped
to the exact source identities in the retained receipt.

Native causal and full TCP/embedded/durability validation remain in progress.
No severe performance regression is declared resolved here. No new PR or merge.

Artifact paths inside historical receipts describe this execution environment;
source trees, patches, hashes, commands and raw test output remain reproducible.
The sparse checkout keeps all Git tree identities but does not download every
historical research blob; no full-content archive claim is made.
