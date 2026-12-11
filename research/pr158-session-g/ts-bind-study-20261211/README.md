# G private TimeSeries binding gate — prepared 2026-12-11

Baseline: `7b434a55b2d6718453ed5857234efed7c9eda8cb`.
Candidate: `8ca3916009a35bfb56f3efea03dcd6edfc7dbb6b`.
The candidate has this exact direct parent. Session A retains integration and PR ownership.
The original candidate `fe94110d` ordinary CI is run `48829916452`; it failed
in two new test address constructors (E0277), while its production release check
succeeded. The fixed candidate has the same direct parent and byte-identical
production source; only those two test expressions and their manifest entry
changed. It receives its own complete ordinary CI. This study branch
excludes only its own exact branch name from the copied ordinary workflow's
push trigger, to avoid rerunning unchanged baseline production CI for harness
edits. All other ordinary push/PR/manual triggers and jobs are unchanged;
the separate two-configuration study workflow still runs on every study push.

## Declared scope

This isolated hosted workflow tests the private weak Executor/paired Binding
change under the unmodified repository release profile: Rust 1.100.0,
opt-level 3, ThinLTO, debug 1, codegen-units 1. It compares `timeseries`
alone and every default service capability, both with `--no-default-features`
and explicit feature lists. A workspace compiler wrapper records the real
rustc argv as JSON before `execv`, avoiding ambiguous multiline Cargo-vv text.
The exact service test invocation must contain all four release settings.

Both arms use the same absolute source and Cargo target path, in sequence.
All original tracked source files are checked against their Git blob IDs,
then the original source manifest is checked before any test overlay.
The parent receives the candidate's nine common tests, byte for byte, and
its separate forced private-alias interleaving witness. The parent's original
production source prefix remains byte identical; the overlay is explicitly
dirty test-only source. The candidate executes the same nine common tests
and its two private paired-binding contract tests. Tests run individually in
fresh processes, `--exact --nocapture --test-threads=1`, with exactly one
passing test required each time. This yields 21 executions per feature
configuration, 42 only if both configurations actually complete.

## Resource decisions

The shared test reports actual Coordinator size/alignment/field offsets,
Waiters size, and caller-thread allocation calls/requested bytes/deallocations/
reallocations for binding, first dispatch, and warm dispatch. The frozen gates
are the directly observable subset of the candidate's `ci-contract.json`:
Coordinator cannot grow and its alignment must remain unchanged; Waiters size
must remain unchanged; binding must remove exactly one
allocation and reduce requested bytes; first-dispatch allocation calls cannot
increase; combined bind+first requested bytes cannot increase; warm calls and
requested bytes cannot increase. Raw increases remain visible.

The common fixture does not emit Waiters alignment. That item of the larger
candidate contract remains unmeasured and must be covered by the separate
whole-process fixture; it is not silently counted as a passed gate here.
These observations do **not** cover all worker-thread allocations, complete
first-use peak memory, CPU, throughput, P99, RSS, network cost, or the final
integrated source. In particular, the larger lazy receiver payload must be
reported, and caller-only savings cannot be promoted to an end-to-end result.
Separate whole-process first-use and performance gates remain necessary before
the candidate is called an accepted optimization.

## Evidence and failure policy

The artifact retains raw stdout/stderr, command completion and timeout receipts,
all original source hash/Git blob manifests, the declared parent overlay,
actual compiler argv, exact test roster, Cargo JSON executable identity, and
the **actual ELF bodies** stored once by SHA256. Source/build worktree moves
are explicit receipts; full worktrees and Cargo target directories are outside
the artifact. Original failures are retained by `if: always()` and must not be
relabeled as product success. No sampling or performance conclusion is made.

The logical hosted runner and CPU affinity are recorded; physical host
exclusivity is not claimed. No local product compilation or benchmark is run
while preparing this gate. The artificial old cross-Waiters mixed-binding
state is a documented private-contract boundary; it is not presented as a
vulnerability of publicly constructible runtime objects.

## Retained first failed attempt

Study `4a2befe954171448f301977b6ca7b74d7938fdfa`, run `48831307928`,
failed in both parent test-overlay builds, before any exact test or resource
measurement. Both actual stderr logs show E0277 for `bind_tests.rs` lines 102
and 107. No candidate performance conclusion is drawn. The unchanged ordinary
candidate production release check cannot stand in for the unexecuted tests.

- timeseries-only artifact `16550040189`: 574,980 B, SHA256
  `7553e65e0d482aab45612c81020843da2004bf73f8e7d17ff6b93a1eba42c376`.
- full-service artifact `16548175939`: 586,673 B, SHA256
  `85d57d078c0af19720fb2695a24f9a5d211c3661e555b4f948094d246ad2aacc`.

The new attempt keeps the frozen base, all test cases, all profile/resource
gates and the entire runner/wrapper implementation. Only its exact candidate
SHA changes to the test-fixture correction. The old candidates, workflow commit,
logs and original artifacts remain available; no sample is reused or relabeled.
