# Session F: second common-oracle round

This is an executable experiment, initially **not compiled or run**. Its source
base is `d8260af048dfd801becb3e0546abaf9bea29afc6`, whose existing correctness
and release-correctness workflow is 48759751790. This experiment does not mix
the health optimization, capability closure, neutral architecture changes, or
G's TimeSeries transport into the four new correctness questions.

`common.patch` adds the same Rust tests to both arms and preserves the parent
behavior. Its replication handoff helper extracts the original production
block without changing its order. Its Cluster progress hook exists only in
test builds and establishes an exact channel-controlled interleaving.
`candidate.patch` changes four production files, with no common test changes.
Each changed production concern remains separately publishable after actual
validation. `expected.json` predeclares 23 exact test names and failure
assertions, plus the complete common-test file hashes.

| Question | Predicted parent pass/fail | Predicted candidate |
| --- | --- | --- |
| Cluster election generation and current voter/quorum permission | 3 / 6 | 9 pass |
| Unchanged direct SAVECONFIG failure and existing transaction boundary | 6 / 2 | 8 pass |
| Replication FAILOVER handoff/history lock order and ABORT | 2 / 2 | 4 pass |
| Sentinel monitor identity, independent auth and transport cleanup | 0 / 2 | 2 pass |

These are predictions, not observed results. Expected parent failures must be
ordinary libtest failures with their specific recorded assertions. The lock
oracles must also report the real schedule marker, history ownership, and
unavailable active mutex before their bounded child deadline. An external
timeout, a missing test, or an unrelated fixture assertion never counts as
the intended counterexample. Every case runs even if an earlier expected
result differs, and all outputs are retained.

The job builds the two arms serially at the same absolute source and target
paths with Rust 1.100.0, complete default server features, O0/debug0 and two
build jobs. It preserves actual Cargo artifacts, source hashes, compiler and
ELF identity, build/test logs, exact exit status, and UTC from the CI runner.
The candidate also runs the complete server library suite. Build failure
receipts are written before compilation; failure artifacts are uploaded with
`if: always()`. No duration in this job is a performance result.

## Boundaries

The Cluster oracle uses production progress/FORCE/voted/promotion and real
filesystem publication, with native values retained. It does not model a
complete network partition or establish joint-consensus membership semantics.
Explicit TAKEOVER remains distinct from quorum promotion.

SAVECONFIG gains a cold immutable-state rewrite path. Shared mutations still
fence on save failure. Existing fences cannot be cleared by a rewrite. The
pre-native-commit preparation/rejection controls retain rollback; existing
post-native-commit Pending publication failure remains conservatively fenced,
including SAVE-only EXEC. Removing that older conservative policy is outside
this repair. Other potentially redundant mutation-save call sites are not
silently treated as unchanged.

The replication fix captures history before taking the active-attempt mutex,
then rechecks Arc identity before changing role. It does not claim atomic
handoff against arbitrary concurrent host Engine writes or add a new WAL
durability contract.

The Sentinel fix gives each accepted monitor name its own address/transport
cache. The loopback oracle checks independent auth/rename context, connection
reuse, actual EOF cleanup, and same-name re-add after observed removal.
REMOVE/re-add entirely between monitor snapshots and stale in-flight monitor
incarnations remain a separate boundary; this experiment does not claim to
solve that ABA case.

Source bundle inputs were independently prepared by the F Cluster,
Replication, and Sentinel reviewers, then composed and formatted identically
before either build. The composed patch hashes are in `expected.json`.

## First execution and fixture correction

Run `48763485840`, job `149909134310`, failed during the common parent compilation before running any oracle. Two expected native byte values had type `Cow<[u8]>` while the observed value is `Vec<u8>` (`lock_tests.rs` lines 232 and 330). Both common arms now use `.into_owned()` in those expectations. No production code, schedule, assertion content, expected outcomes, or timeout changed. The complete original job log is retained in the `raw_log` field of `initial-build-failure.json`; this compile failure is not a correctness counterexample.
