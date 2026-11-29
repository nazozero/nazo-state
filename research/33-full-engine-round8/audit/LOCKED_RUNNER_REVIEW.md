# New locked controller: independent static review

**Static admission passes** for `scripts/run_locked_plan.py` SHA-256
`a197177e30dd2880bc4617400a93df91f2b94d50f9290aef14c6e942d8bbf7aa`.
This is permission to proceed through the separately required build/correctness
admission and frozen plan, not a claim that any formal result has been measured.
This reviewer ran no benchmark or generic controller job.

Reviewer: `full_harness` agent, author of the original measurement harness and
archive codec, but not the locked controller or C2 engine patch. The production
ownership/Drop review, actual C1 ELF review, interrupted C1 provenance and C2
controller/numeric admission remain separate evidence.

## Reviewed execution and failure boundaries

| Boundary | Observed final implementation |
|---|---|
| Initial identity | Checks every build-receipt source hash, actual ELF hash, compiler/features, frozen normal-plan hash, process count and unique IDs before launching. |
| Parent and child affinity | Saves the complete inherited CPU mask before pinning the controller to CPU 0; requires CPUs 0 through 8; restores that full mask in `preexec_fn` before the child ELF starts. The harness can therefore enumerate and pin its intended workers. |
| Cooperative lock | Acquires `/tmp/nazo-state-round5-timing.lock` before the attempt checkpoint and subprocess. The lock covers full child setup, operations, validation and destruction until child exit, then remains held through result persistence. |
| Lock identity | Checks the named inode/device after acquisition and again after child completion. A missing/unstatable path becomes a recorded protocol observation error, `lock_path_stable_after_child=false`, and `lock_inode_after=null`; it does not bypass result preservation. |
| Attempt evidence | Atomically writes and fsyncs the attempt ledger before launch. File data and the parent directory are synced after replacement. |
| Result evidence | Retains raw stdout/stderr, exact stdout SHA, job arguments and outcome in an immutable per-job gzip; the ledger records its compressed and raw hashes. Validation/process exceptions become failed records. `KeyboardInterrupt`/`SystemExit` are not swallowed. |
| Emergency reserve | Reserves 64 MiB on the output filesystem. ENOSPC during atomic writes releases that reserve and retries. If the prelaunch ledger consumes it, the job becomes `not_launched`. If a completed record consumes it, subsequent launches stop. |
| Protocol failure | Saves the executed result, records the protocol failure separately from engine failure, and stops subsequent launches. The final complete flag cannot pass with recorded failures. |
| Derived archive | Rebuilds canonical single-member gzip from the immutable per-job records and checks their compressed/raw hashes first. It keeps runner-compatible FNAME, mtime, compression level and per-record flush behavior. |
| Final gate | Requires the entire plan, no failures and unchanged sources, ELF, plan and build receipt. The controller rejects an existing output directory and contains no resumer or attempted-job replacement path. |

The child-affinity correction is essential: launching a child after restricting
the parent to CPU 0 without restoring its initial mask would change what the
harness sees as available CPUs. Launch this controller with the intended full
initial affinity; do not wrap its actual execution in `taskset -c 0`. CPU-0
wrapping is appropriate for the separate static audits and archive work.

Post-child inode observation failures previously occurred before result
persistence; the final version now records that condition and preserves stdout.
The final version also stops when the emergency reserve is consumed, including
before a child if the attempt checkpoint itself needed recovery. Those reviewed
issues are closed in the SHA above.

## Meaning and limits of the protocol

This is a cooperative advisory lock, not proof of physical host exclusivity,
frequency control, or absence of nonparticipating workloads. Manifest and receipt
state that limit explicitly. Waiting for the lock is recorded separately and is
excluded from the child interval and active budget. The controller's
`process_exited_utc` is an observation made after controller-side validation; it
is not a precise kernel process-exit timestamp.

The emergency reserve and immutable per-job records address the observed ENOSPC
failure mode. They do not guarantee survival of arbitrary process termination or
unrecoverable filesystem failure. The final canonical gzip remains a derived
view and could itself fail to write; the durable job records then remain the
recovery basis, and no complete campaign may be claimed until its evidence is
reconstructed and audited. Regenerating that view does not authorize rerunning
executed jobs.

Diagnostic mode checks the phases feature and sampled stage-sum conservation,
then uses a copied object with `phases=None` solely to reuse the original normal
operation/oracle checks. Raw diagnostic stdout remains intact. Such output is
still a diagnostic pass, not a normal timing winner. Its detailed stage
statistics require separate analysis.

## Prepared independent C2 numeric audit

[`audit_locked_c2.py`](audit_locked_c2.py) is prepared for the new three-control
C2 panel. It imports only the independent `check_plan`, `check_row`, and
`check_csv` logic from `audit_campaign.py`; it does not import the runner or
harness and does not apply the original C1 mandatory-source list to C2.
The imported numeric core is frozen to SHA-256
`d282a429d8bb67f817792e3013757179d7cf21fe5f1221ffd0a7a4c7c7b3053f`;
the wrapper rejects a changed core before importing it.

It binds the frozen C2 plan SHA
`027f15c32ef1857638931bbe53ad5e52e1af8f5338c2edb5fcb2044370b8be91`, requires
all 144 jobs / eight conditions / three repeats and all three named controls,
and checks all 14 actual isolated C2 engine/harness build inputs. This includes
`unlock-order/engine/src/store.rs`, the frozen F7 Baseline, the distinct C1
`retirement.rs` control, the actual C2 main, both Cargo manifests/locks, toolchain
selection, and engine modules. Source hashes must appear in the build receipt and
match both current bytes and the plan's source bindings.

The controller and auditor use `validation/BUILD_NORMAL_BINDING.json`, SHA-256
`771dd6316ce4a45f39f553311bd577e3017829e5365a9321ea93ca13f5c9ff3c`.
This is explicitly an existing-ELF schema binding, not a new build. The original
author build receipt, historical raw receipt and later commit-binding receipt
remain hash-bound and unchanged. The auditor verifies the exact union of 22
admitted source/configuration/plan inputs against the original admission and
current bytes. The independent `C2_BUILD_BINDING_REVIEW.json` also records a
direct comparison with the corresponding Git blobs at `1704eff`. That commit
establishes post-build byte equality; it does not rewrite the actual precommit
generated-source build history.

For each result it checks frozen arguments, complete role/worker counts,
affinity, exact histogram bins and nearest-rank percentiles, P99.9 sample
admission, CPU/rate arithmetic and CSV values. It also compares each canonical
record byte-for-byte with the corresponding immutable job gzip, verifies all
ledger/raw/stdout hashes, verifies the recorded lock identity and timestamp
enclosure, and requires the declared full child CPU mask. It rejects gaps,
extra records, failed/unlaunched attempts, protocol failures and incomplete
receipts rather than treating a subset as a completed C2 panel.

Preparation checks executed on CPU 0: Python syntax/import, all required C2
paths present, frozen SHA matches, and independent plan expansion. The latter
recomputed **144 processes and 180,000,000 operations**. No formal C2 numerical
audit has run yet, because no completed C2 dataset was supplied to this review.

After the completed campaign, the invocation is:

```sh
flock /tmp/nazo-state-round5-timing.lock taskset -c 0 python3 \
  research/33-full-engine-round8/audit/audit_locked_c2.py \
  --campaign /path/to/completed-c2 \
  --plan research/33-full-engine-round8/unlock-order/PLAN.json \
  --build-receipt research/33-full-engine-round8/unlock-order/validation/BUILD_NORMAL_BINDING.json \
  --output /path/to/new-independent-c2-audit.json
```

Both plan and build-receipt paths above are the auditor defaults. The reviewed
auditor SHA-256 is
`99c62696774976dba9ea7c92d7e5e337de0dd192b796c11e701f0b62cc60cbd2`.

The numerical audit does not establish linearizability histories, pure lock-wait
durations, coherence traffic, or offered-load SLOs. In particular, this panel's
uniform transactions use fixed adjacent shard pairs; its observations do not
automatically generalize to arbitrary partially overlapping transaction sets.
