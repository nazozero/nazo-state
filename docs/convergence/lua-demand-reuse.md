# Session D: exact native ELF reuse after a reader-only failure

## Boundary

The original study is run `48839008374`, study head
`7e98d1d499cf23cafb4a4dce5ac444403b744f27`. Its conclusion remains **failure**:
one rejected AA prefix row, zero accepted AA measurements, and no AB. Its Rust
driver emitted `settings.start_lead_ns = 20000000`; the frozen protocol stores
that same value in `families.activation.start_lead_ns`, while the original Python
reader compared the driver settings only with `protocol.settings`. The minimal
reader repair uses that exact frozen additional field. It changes neither the
protocol nor any measured Rust byte. A successful process and checked replies in
the rejected row are not accepted performance evidence.

This entry point reuses the four original native server/driver executables only
after an independent same-job gate verifies the original artifact. It performs
no product compilation and does not claim to have rerun the original public or
private correctness tests. The original public logs and runtime identities are
revalidated by the compiled-input gate; the new 108-cell smoke validates the
complete current reader and runtime contract using the retained executables.

The fixed original artifact is `16555642139`, named
`native-lua-demand-full-lifecycle`, with 545,493,354 bytes and SHA256
`97b70c83dc6267452716157bbf935b303e826b9f10c95d99dbb2953f2929c365`.
It is downloaded once directly in the isolated Actions job. It is not downloaded
to the shared local workspace or migrated through a model context.

## Fixed execution order

1. Check the current source inventory and Python control suites. Fetch native
   Git objects for original study `7e98d1…`, common parent `f7ca675…`, candidate
   `c75287c…`, and production base `7b434a5…`.
2. Start the unchanged 16,200-second global soft deadline. Read current allowed
   CPU affinity and original bytes of the guest package/core/sibling topology;
   reserve the last complete observed core group for the TCP driver and all
   other complete groups for the server. At least two observed groups are
   required. This does not claim host physical exclusivity.
3. Download the frozen **failed** source artifact. Check its run, head, artifact
   metadata, complete ZIP length and digest. Do not send the GitHub token to the
   storage redirect; do not retry a different run or artifact.
4. Run `demand_compiled_gate.py` from the frozen reviewed source against that ZIP
   and the native Git repository. Require
   `pr158.independent-demand-compiled-input-gate.v1` with status
   `verified-compiled-inputs`, zero findings, four actual ELF bodies, ten actual
   runtime rlib bodies, and four original named public executions. The receipt's
   source conclusion must still be failure with zero accepted measurements.
5. Copy each of the four body-verified ELF files to one new execution location,
   rehash it and check ELF magic before making it executable. Only the executable
   path fields in the original build identities may change. Keep original
   compiler commands, compiler host, timestamps, features, native profile and
   runtime paths as original provenance. New tool source is separately inventoried.
6. Run **108 SMOKE cells**: all 54 cases once for each arm, alternating the first
   arm by case. Use the original full duration and sample requirements. Independently
   re-read every row and actual driver output. SMOKE is contract-only and cannot
   satisfy AA, produce a performance adoption decision or be stitched into AA.
7. After all 108 contracts pass, start a fresh 1,728-observation AA panel. Recompute
   all 54 original median gates and both order strata. An unstable complete AA
   yields an inconclusive study and no AB.
8. Only after AA admission, start a fresh 1,728-observation AB panel. Its final
   analysis supplies both AA and AB raw inputs and recomputes the whole original
   AA gate in that invocation. It also rechecks the 108 complete smoke contracts.

The 180-second case deadline, five-second AND 10,000-command steady windows,
30,000 scheduled GETs in each activation cell, 20 ms start lead, cold observation
deferral, CPU scopes, paired orders, repetition counts and AA tolerances remain
unchanged. Smoke takes its time from the same 270-minute soft budget. There is
no smaller smoke window, profile change, selected-case smoke, retry, old-prefix
continuation or edited timestamp.

Immediately before any smoke or performance panel, the coordinator records the
actual filesystem total, used and free bytes, observation time and path in
`manifest.storage_preflight`, saves that manifest, and refuses to start with less
than 8 GiB free. This is a conservative prospective gate, not a guarantee that
every possible histogram and filesystem overhead will fit. It changes no cell,
sample, window or budget. The previous 3 GiB version's complete 260-control logs
and source-hash receipt remain in
`docs/convergence/lua-demand-reuse-controls/pre-storage/`; the same six suites are
run again against this final storage-gate source.

## Evidence and accounting

The new `manifest.json` explicitly declares `artifact_reuse`. It binds the old
manifest and AA metadata by fixed byte count and digest, the live independent
gate receipt and sidecar by their actual new byte digests, and the gate tools by
fixed reviewed source digests. Receipt times are real execution times, so the
receipt digest is computed after execution; it is not fabricated in advance.
The new gate command must finish before the new-host `verified_ns`, which must
precede smoke and performance observations. Old monotonic times are only checked
against other original-host times.

`origin/` retains the original small raw manifest, metadata, source files,
compiler/public-test commands and logs, private receipts, CPU topology, rejected
prefix and independent compiled-input gate outputs. Other original upload roots,
such as preflight logs, remain under `origin/archive-extras/`. Original body files
are not duplicated in this tree: four executables are retained once in the new
arm directories; ten rlib bodies remain in the fixed source artifact and are
stream-hashed there by the independent gate. The original ZIP remains a temporary
download and is not uploaded a second time.

The seven common Rust files stored next to the new tooling are read with native
Git from `7e98d1…` and must match the original compiled-source hashes. The newer
maintenance tree has a Rust lint-only change; it is not mislabeled as the source
of these old executables. `common/` Python files come from the current reviewed
reader/orchestrator, and its inventory records their actual bytes.

Each new case gets a fresh data directory. Every complete smoke and measurement
cell retains its real full report, including activation arrivals, replies,
normal reopen checks, CPU clocks, process memory and observation-buffer costs.
Complete-cell waited-child CPU and inner process CPU are alternate ledgers and
are never added. The source and profile remain the original native O3 / ThinLTO /
debug 1 / CGU 1 pair, not the older completion/cache profile.

Any gate, smoke, cell or analysis failure stops the sequence and retains a
partial manifest and the actual files already produced. Ordinary error paths
retain available prefixes; panic or forced termination does not promise a
complete last buffered arrival table. No partial cell can become a performance
sample. Panel supervision allows 20 seconds for cleanup after the soft deadline;
it does not grant more measurement time. The 300-minute workflow always uploads
the new evidence and preflight logs, preserving the remaining time for hashing
and upload.

## Entry point and controls

The dedicated workflow is `.github/workflows/d-demand-artifact-reuse.yml`, with
the dedicated push branch `research/pr158-session-d-demand-reuse-20261211`.
It installs Python, not a Rust compiler toolchain. The command is:

```sh
python3 tools/redis_compat/lua_demand_reuse_ci.py \
  --repository "$GITHUB_WORKSPACE" \
  --protocol tools/redis_compat/demand_protocol.json \
  --output "$RUNNER_TEMP/demand-reuse-evidence"
```

The read-only GitHub Actions token is supplied to the download child only, not
to the measured executables. The shared heavy-work lock is held across the gate,
smoke and full panels. All names are one-shot, and existing output/data paths
are refused.

`test_lua_demand_reuse.py` uses small synthetic fixtures and no product process.
It covers failed-origin identity, compiled-input and body binding, preservation
of old provenance, original native Git source selection, nonduplication of
compiled bodies, full-contract smoke admission, rejection of truncated or
relabeled smoke, AA failure without AB, and the two-input final AB audit. These
controls validate tooling behavior; they do not establish that the real gate,
smoke or performance experiment has passed. Their logs and source hashes are
retained under `docs/convergence/lua-demand-reuse-controls/`.
