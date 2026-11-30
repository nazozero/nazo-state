# Independent acceptance-tool review

Reviewed the convergence `acceptance/` code, source origins, version pins,
prospective criteria and README. This is an implementation/measurement-contract
review. No performance campaign was run by this reviewer.

## Confirmed measurement boundaries

- All four binaries (closed, open, observer and the separate crash witness)
  import the current root `nazo-state` crate via the path
  dependency. The U9-derived scheduled-response harness no longer substitutes an
  F8 parent crate for the final candidate. Historical open results still retain
  their F8 identity; new binary runs will have a new identity.
- Official `kevy-embedded =7.0.0` and its locked component crates are used without
  the private high-bit routing control. The available 57-package registry cache
  snapshot before final lock pruning was checked against exact locked archives
  (2,300 files, zero mismatches); new builds also perform that archive/source
  verification against their own final lockfile before and after compilation.
- Each closed pass reports its own operations, wall, CPU and HDR populations.
  Sampled and full latency are separate interventions. The validator recomputes
  P50/P95/P99/P99.9 from recorded histogram buckets; role/window P99.9 uses its
  own 100,000-sample gate. Empty populations retain null tails.
- Closed CPU includes the calling process and any managed external server;
  process endpoints and worker CPU remain separate. Server ticks are not
  relabelled as high-resolution engine CPU. RSS/PSS accounts for client plus
  server, and sampled peaks are not claimed to be instantaneous maxima.
- Open measurements retain the scheduled due-time boundary, warmup debt and
  drain. No actual producer enqueue event exists. API wall contains adapter work,
  verification and scheduling; neither API wall nor inherited FIFO area is
  relabelled a unique engine bottleneck. The whole process CPU is ineligible if
  warmup debt exists or its initial snapshot is late; thread cohort CPU is a
  separate scope.
- Durable comparison is restricted to successful, true-changing, single-key
  synchronous operations. Clean reopen and effective configuration are checked;
  independent ACK-ledger/crash and physical power-loss gates remain separate.
  Multi-key failure/crash equivalence is not falsely assumed from tx2 success.
- Plans retain finite cell counts and explicit repetitions. Failed/missing
  attempts prevent data-valid completion and cannot be retried under the same
  ID. The tool never issues production approval from data-valid alone.

## Concrete findings raised and corrected during review

1. **Build identity.** Initial source receipts allowed Cargo/compiler/target
   overrides despite an explicit Rust version print. The author now rejects
   non-allowed Cargo/Rust overrides and effective ancestor/CARGO_HOME config,
   records actual tool binary hashes, and requires pinned clean-source server
   build receipts for formal plans. Version-banner-only servers remain smoke-only.
2. **Role histogram integrity.** Initially, role bucket totals could disagree
   with aggregate buckets, and a pure read could attribute samples to writes.
   The author added bucket-union and role-operation consistency checks.
   Independent synthetic validation: the legitimate fixture passed; both wrong
   role assignment and inconsistent role buckets were rejected. See
   `acceptance-negative-review.json`.
3. **Open CPU/memory completeness.** Initially, missing external CPU or RSS/PSS
   could quietly yield absent comparison metrics. The author now requires these
   inputs and recomputes total process-plus-server CPU/op. Independent synthetic
   validation: a valid fixture passed; missing server CPU, missing server memory,
   a wrong CPU denominator and inconsistent worker HDR were all rejected. See
   `acceptance-open-negative-review.json` (reviewed script SHA recorded there).

## Additional fixes independently verified before freeze

- The author added complete, unique worker identities, per-worker role/CPU totals
  and open scheduled-window identities. Independent synthetic controls preserved
  valid closed/open fixtures and rejected a missing/wrong worker, wrong summed
  CPU, wrong window ID and missing window. See `acceptance-coverage-review.json`.
- The author corrected cleanup of the process group owned by a closed harness
  even when its leader has already exited. The reviewer independently launched
  a tiny owned leader/child test: the leader exited while the child remained
  live; `stop()` then removed the live descendant. See
  `acceptance-orphan-cleanup-review.json`. This was a process-control test,
  not a benchmark or permission to signal unrelated research processes.
- The final audit entry point initially accepted an empty plan as a valid 0/0
  campaign. It now rejects empty rows, a wrong plan schema and repeated/empty
  row identities. Independent controls confirmed all three rejections while
  preserving data-valid offline audits of the author's existing 41-case smoke
  and one-job/eight-phase observer artifacts. No workloads were rerun. See
  `acceptance-plan-review.json`. Relocating an artifact directory with
  `--runs-root` leaves the frozen plan bytes/SHA and complete receipt row
  comparison intact.

## Separate acknowledged-write crash witness

The added `acceptance/crash/main.rs` and `acceptance/crash.py` are correctness
tools, with four engines and predetermined ACK cutoffs 17, 257 and 4097. The
recorded original F8 commit, source paths and two original SHA256s in
`SOURCE_ORIGINS.json` were independently checked against git objects. The
current derivative receives its own source/build identity.

- The writer performs one synchronous put, writes and flushes that operation's
  complete ACK line, and only then starts the next put. The controller validates
  a contiguous sequence and each key's mapping, sends SIGKILL to its own Popen
  child, and continues draining stdout through EOF. Embedded owners and server
  owners must return the actual SIGKILL status. Server clients must report the
  expected disconnected-writer failure. No graceful shutdown or manual final
  sync occurs before this recorded crash event.
- An independent owned-process fixture wrote 257 complete ACKs plus a partial
  tail atomically. Although SIGKILL was requested at ACK 17, the controller
  retained all 257 complete records, the exact per-key ledger and the partial
  tail; the child returned -9. This was a synthetic pipe/cleanup check, not a
  database crash result. See `acceptance-ack-drain-review.json` for its reviewed
  controller SHA.
- The root reviewer identified that the inherited oracle accepted arbitrary
  future valid payloads. The single sequential writer and complete ACK drain
  permit at most one global unacknowledged operation. The revised oracle binds
  every recovered sequence to `total_complete_ACKs + 1`, while requiring its
  exact key mapping and full deterministic payload. It rejects missing/stale
  acknowledged values, corruption, truncation, another key's payload and a
  phantom later sequence. The one possible complete unacknowledged value may
  be present or absent. The new phantom-future negative control matches this
  contract.
- Redis/Valkey are checked by INFO PID against the controller-owned child
  before any mutation. CONFIG GET independently checks `appendonly=yes`,
  `appendfsync=always`, `no-appendfsync-on-rewrite=no`, no eviction, and the exact
  owned directory for both writer and recovery. Native modes use the root
  durable API and official Kevy's `AppendFsync::Always` path.
- This review caught missing retention of the formal server build receipt in
  crash output. The author now embeds that receipt plus its path and SHA, and
  verifies server ELF identity before each case and after the campaign.
  Helper/source hashes are bound too. Failures and unrun cases remain visible;
  the one-case Nazo smoke explicitly records `functional_only=true` and cannot
  close the cross-engine gate.

The default crash data directory is excluded by `acceptance/.gitignore`; a
`git check-ignore` check confirmed retained failed-case WALs do not enter the
source manifest. The manifest checker enumerates tracked/new nonignored files,
rejects symlinks before skipping non-files (including dangling/directory links),
and compares complete content-hash/file sets. The manifest's own digest remains
an external commit/handoff identity rather than a self-hash.

These cases address successful single-key synchronous writes under process
SIGKILL. They do not establish physical power-loss behavior, device-cache
durability, arbitrary EIO handling or multi-key crash atomicity. The formal
twelve-case cross-engine run remains an external acceptance task.

All concrete implementation findings raised by this review have been addressed
and the relevant rejection/cleanup behavior independently checked. No remaining
tool-publication blocker was identified in this scoped review. The author's
41-case four-engine smoke and final build receipts remain separate validations;
the reviewer did not generate those observations. This review's synthetic controls,
ACK-drain fixture and child cleanup test supply no throughput, tail or hardware
evidence.

## Frozen functional evidence checked

After the author declared the tools frozen, this reviewer checked
`acceptance/VALIDATION.json` and all 205 indexed files plus the index in the
206-file `acceptance/validation/functional-evidence.tar.gz`. Its SHA256 is
`4b8564549dbb341b5c62213c74900f1c843dfe9a870cc9f6c9427efc9cbf753e`.
Every archived file length/digest and all nine retained command-log digests
matched. The final build receipt's 28 source inputs match the current tree;
its dependency check records 48 registry packages and 2,129 source files.
The retained logs report 19 Rust tests passed, zero failed, three explicitly
ignored external-Valkey entrypoints; 11 Python tests passed, with fmt and
strict release Clippy successful. See `acceptance-freeze-review.json`.

The original 41-case, one-process/eight-phase observer and one Nazo ACK17
identities were preserved. Their disclosed source-map differences and
per-binary equality claims were independently recomputed and matched. In
particular, the original closed/open smoke ELFs equal the final ELFs; its older
observer ELF is explicitly different and was not relabelled. The separate
observer and crash functional runs use their final ELFs. Later verifier-only
changes are disclosed as new source identities. No formal performance or
twelve-case cross-engine crash campaign is claimed by this evidence.

## Remaining external gates

Formal external runs, source/compiler/ELF receipts on that host, stable hardware
allocation, qualified memory/CPU observations, cross-engine acknowledged-write
crash behavior and V's final security review remain pending. A separate direct
official RustSec database review at fixed revision
`05e4504a7e156a2c313ce29dd5b4c15cd76ce1dc` is now available in
`docs/convergence/evidence/RUSTSEC_REVIEW.md`: 1,570 advisories, 92 real Rust-semver
range decisions, and zero active package-version matches for the cleaned final
25-package root lock. It is not cargo-audit output, an exploitability proof or a
zero-vulnerabilities claim; its stated exclusions (including yank status) remain.
Prospective numeric criteria are engineering thresholds, not already-observed
confidence intervals or proof of superiority.
