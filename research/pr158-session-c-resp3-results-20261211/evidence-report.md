# Session C: RESP3 spans candidate 3226 evidence, preserved without reruns

This package preserves the completed mechanism counterexample, independent
audits, product CI logs, and the separate research CI source-manifest failure.
No compiler, product executable, TCP client, benchmark or CI rerun was executed
while preparing this package. No repository was edited. The mutable session
checkpoint is deliberately outside this evidence package.

## Source identities and observed outcomes

| Evidence | Identity | Outcome and scope |
|---|---|---|
| Baseline product | `3207c15d75d926846fde6d3e368d4de81a4dca3d`, tree `c91a238e945668baa3a291efc6ee47609bcacc4b` | Complete original parent codec retained |
| Candidate product | `3226f1cd42d45da09893312179d9f5096c01143a`, tree `34deb721fd539a0c54bb236e97d85bad09725465` | Direct child of baseline |
| Research source | `2643ea84c68bef6f5701f03e0e54f509df3a4909` | Research/workflow-only additions over the candidate |
| Mechanism gate `48805063131` | Retained `result.json` | `completed_counterexample`, exit 2; 26 exact tests passed, ledger complete, adoption false |
| Product CI `48801582846` | Both complete product job logs | SUCCESS as reported by root; logs retain passed frozen-identity checks, the three new tests, and all later stages |
| Research companion CI `48805062963` | Both complete research job logs | Both fail at frozen source identity for the same 19 missing research/workflow entries |
| Prepared 24-case TCP study | Separate preparation, not this gate | Not executed; no throughput, P99, CPU or TCP acceptance result |

The mechanism run began at `2026-12-11T14:41:41.378168+00:00` and ended at
`2026-12-11T14:42:31.419190+00:00`, as recorded by its runner. Its failure label
is the deliberate preserved memory counterexample, not a failing positive
semantic test.

## Archive and receipt verification

Original ZIP: `session-c-resp3-gate-48805063131.zip`, 231,607 bytes, SHA256
`55b4bed9671db2fce662fb1377d5c6d68adac09061cacdbe0e14fc5ce39bdbbc`.
All 160 members passed CRC checks; they contain 1,289,641 uncompressed bytes.
The ZIP is preserved under `archive-v1/original/`, with every member copied
unchanged under `archive-v1/artifact/`. `archive-v1/members.json` records each
member's SHA256, size and CRC. `archive-v1/verification.json` records 1,484
successful archive/identity/receipt checks, from the first audit execution.

The receipt checks cover all 47 completed commands and their retained stdout
and stderr bodies, all 10 actual compiled/helper source bodies, all 514 product
input before/after receipts, the 134 Cargo artifact records, and 220 dependency
copy receipt links. Before/after equality of product input receipts is a
recorded-source guarantee; it does not materialize all 514 product files here.

The frozen manifest also lists historical `manifest.json` and
`cross-manifest.json`. Their bodies are absent from the original ZIP. Exact
matching copies from the frozen preparation are retained separately under
`archive-v1/local-frozen-supplement/` and explicitly labelled as local
supplements. They are not relabelled as original run artifacts.

The ELF bodies, core rlib, compiler ELF and dependency bodies were excluded by
the original artifact policy. Their reported hashes are preserved but cannot
be independently recalculated from this ZIP. The complete parent codec body
is present, with Git blob `63c6e6266b23ae9cf009fc846a521e8fca86528b`.

## Independent mechanism findings

The independent audit is copied unchanged under `independent-audit/`; its
`audit.json` SHA256 is
`3d8894603f46dc65f731aa7e32c8f7000fb2d70dbb9efc7a8d5b8726e4d6c844`.
It recomputes the original 264 data rows, excluding the one schema header:
22 cases × 2 prefix schedules × 2 arms × 3 ownership stages.

| Observation | Independent result |
|---|---|
| Requested-byte peak over all 44 paired paths | 28 higher, 0 lower, 16 equal |
| Actual extended fallback shapes, excluding ordinary API control | 26 higher, 0 lower, 16 equal over 42 paths |
| Ready-for-command live requested bytes | Equal on all 44 paths |
| Cumulative allocation calls, reallocation calls, gross requested bytes at matched final ownership | Equal on all 44 paths |
| Released live requested bytes | Zero for all 88 arm/path observations |
| After-normalize live allocation objects | One extra candidate span allocation on 42 successful paths |
| Largest after-normalize live requested-byte delta | 16,777,216 bytes |
| Largest whole-lifecycle peak delta | 65,536 bytes |

These are allocator-request layout bytes. They do not measure RSS, usable
allocator capacity, fragmentation, or the allocator's internal realloc overlap.
The ordinary GET case directly invokes the normalization API; ordinary TCP
requests do not enter this fallback, so its two paths are a control, not evidence
of an ordinary TCP regression.

The two prefix schedules are executions of deterministic geometry, not
independent statistical samples. The small-payload n513 attribute, streamed
and chunked inputs are shorter than 16 KiB: their nominal 16 KiB stepped
schedule actually makes one complete-input call. All two-schedule observations
match; this does not turn 44 paths into 44 independent repetitions.

Both implementations still materialize accepted argument payloads in the
normalized wire. Removing the second ordinary parser does not remove that
copy. The original ordinary bulk parser skips payload contents by length and
checks framing; no quantitative memcpy counter, bandwidth reduction or CPU
benefit was measured. All peak and stage counterexamples remain retained.

## Build and semantic boundaries

The gate built a real `nazo_state` library with all eight features:
`fixed-clock,json,key-watch,persistence,probabilistic,search,timeseries,vector`.
Raw Cargo JSON directly proves O0, debuginfo 0, debug assertions and overflow
checks enabled, and `fresh=false`. The Cargo invocation was not verbose; core
LTO/CGU evidence comes from retained runner configuration/declaration, not a
captured core rustc argv. The cross-module tests were directly built with O0,
LTO off and CGU 128; the allocation probe was directly built with O3, LTO off
and CGU 128. Both explicitly link the same run's real O0 core rlib.

All 26 selected tests have separate `--exact` invocations and actual one-passed
stdout records. They exercise complete parent/candidate codec modules and
normalization oracles. This gate did not build or execute Connection or the TCP
server. It did not execute the prepared network101/tracking45/new72 full-service
gate, nor the 24-case paired performance panel. It establishes no service
throughput, CPU, latency or persistence acceptance result for that panel.

Product CI is separate. Its actual command runs release workspace construction
through `release_observe.py`, with the service package CGU override set to 128.
Exact Cargo.toml and observer blobs are identical between baseline and candidate.
Cargo.toml declares ThinLTO, release debuginfo 1 and default CGU 1; the actual
service override changes service CGU to 128. This is source/command linkage to
the ThinLTO product release profile, not an independent verbose-rustc-argv proof
and not the LTO-off mechanism/performance profile.

`ci-review-v2/review.json` indexes the complete logs without listing every
individual test. Product correctness includes frozen identity, Rust dependency
checks, formatting, full-feature Clippy, core feature profiles, all-feature
workspace tests, capability-absence variants and acceptance checks. The three
new span tests each have an actual `... ok` line in the all-feature workspace
stage. Product release includes frozen identity, a release build whose observer
records `command-returncode=0 shell-status=0`, admission, ordered pipeline,
write-contract/fault checks, directory-sync checks and owned-many durable
checks. The fault-test binaries built through `cargo test --no-run` use their
test profile; they are not relabelled as release binaries.

## Research companion failure and minimal repair

Both research jobs report the same 19 entries with `expected: null`: the
dedicated workflow plus 18 research files. The inherited manifest has 2,415
entries; the actual research checkout has 2,434. The checker uses
`git ls-files -z --cached --others --exclude-standard`, covering all nonignored
tracked/new files regardless of extension. It excludes its own output manifest,
skips non-files and rejects symlinks. This is not a rule specific to `.rs`.

Updating only the manifest would encounter the research runner's second
restriction: its product-to-research path guard originally allows only the
dedicated workflow and the study directory. A complete repair therefore needs
two narrowly constrained changes: record the 19 added files in the manifest,
and allow that manifest path while validating all previous product entries and
metadata are unchanged, the additions are exactly the permitted research paths,
and all new entries match actual bytes and SHA256.

The concrete proposal is under
`ci-review-v2/unapplied-minimal-repair/minimal-repair.patch`. It preserves all
2,415 existing entries and metadata, adds the exact 19 entries, and includes the
modified runner's new hash. The proposed runner syntax is checked; the proposal
has not been applied or executed. Later additions or edits require a new exact
freeze. It neither excludes the research directory nor relaxes product source
identity. Root's separate results-worktree manifest maintenance is outside this
proposal.

## Preparation history and reproducibility

`archive_gate.py` and its initial identity are retained. Its first execution
passed. The first `diagnose_ci.py` pass incorrectly assumed every
`release-observe` line was JSON; `ci-review-v1/review.json` preserves that parser
error and the initial script remains unchanged. `diagnose_ci_v2.py` only changes
that parsing branch to preserve plain status lines, and `ci-review-v2/review.json`
completes successfully. Original CI logs, thresholds, raw observations and
candidate product code were unchanged.

All five complete supplied job logs are under `ci-review-v2/original-logs/`,
including both failed research jobs. `EVIDENCE-INVENTORY.json` records every
package file except itself and its detached SHA256. The evidence package does
not include the mutable checkpoint or any claim that the candidate is accepted.
