# d349 common / completion: normal checked-in release artifacts, r1

This source-only package prepares two independent artifact-build jobs. It does not run a product, correctness test, allocation observer, workload or benchmark. Root reviews and publishes it. No candidate is accepted or merged by a successful build.

## Exact pair

| Role | Remote source commit | Exact Git tree |
|---|---|---|
| parent | `ccc32529f1aac052365e6124f513c040d8d9c7ea` | `aee6346a0875bde387e03df6e0795bc0b0681b0f` |
| completion | `4b02be631d23fe9cd512c6e13bec2bc4e4bf0eb7` | `f244193c8e700daf7a49a8c9872335916d0e4e6b` |

The parent is the common-oracle child of `d34931731a2aeb5585c93c7d323a76c079c8ea8c`. Its only changes from d349 are appended tests in the existing `#[cfg(test)]` work-tests module and source-manifest metadata. It is named by its real identity, not presented as a d349, ff77, or main artifact. The same test file is present in both arms. The candidate changes reactor completion ownership plus source-manifest metadata; it does not contain the independent worker/affinity candidate.

The equivalent local source commits used for preparation are `6a887d740973d8dacb6f7e02e6a35b882c8dd6c4` and `601e878cc252e328dd77d9c3f4fdec7b4accfe04`. Their actual tree OIDs match the recorded remote publication trees above. The remote commit objects were not locally available at the initial lookup; the exact remote IDs come from root's immutable publication receipt. CI independently checks both its actual HEAD and tree before building.

No third role or placeholder is accepted. A frozen independent worker/affinity candidate can be added only in a later separately reviewed revision.

## Checked-in default CGU1, not the old service128 diagnostic

This package derives from the normal full-service builder that completed run 48839094609 for 7b. That previous build used an explicit **service CGU128** override. Its implementation, flags, ownership handling, five-link sequence and source identities are retained as historical provenance. Its artifacts are not reused or relabelled as this pair.

The new package uses the exact checked-in release profile:

- Rust 1.100.0, compiler commit `0ef1bc386059596dada8fb65b50425aab2ea637a`.
- O3, ThinLTO, debuginfo 1, codegen-units 1 for both core and service.
- Cargo jobs 1; no CPU-specific target specialization.
- **No `profile.release.package.nazo-state-server.codegen-units=128` override.**
- Manifest profile is `release`, with `service_codegen_units=1` and `service_codegen_override_applied=false`.
- Builder kind is `single-normal-cargo-completion-d349-default-r1`.

Each arm runs one normal Cargo service build:

```text
cargo build --release --offline --locked --message-format=json-render-diagnostics \
  -p nazo-state-server --lib --bin nazo-state-server -vv
```

The added `-vv` records actual rustc commands. It changes Cargo verbosity, not product source, compiler configuration or workload. The builder retains and validates exactly one fresh core-lib, service-lib and service-bin invocation, each with O3 / CGU1 / debuginfo1. It rejects CPU target specialization, enabled release checks and abort-on-panic overrides. For library ThinLTO inputs it accepts Cargo's link-time bitcode command; the service binary must explicitly use ThinLTO. The complete parsed argv and original stderr hash are saved in `normal-rustc-contract.json` and the normal build manifest. This parser is source-reviewed preparation only until the real CI build succeeds.

The project release profile, core Cargo manifest, service Cargo manifest and Cargo.lock are byte-identical across 7b, d349 and both new arms. The normal full service features remain exact:

- Native: `fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector`.
- Service lib/bin: `cluster,default,json,lua,probabilistic,replication,search,sentinel,timeseries,vector`.

Native has no artificial `default` marker in this service dependency closure. No marker is erased during comparison.

## Normal build and five driver links

Before the one Cargo build, the inherited builder obtains locked offline metadata and cleans every repository-local package in its owned target. Every repository-local compiler-artifact must be fresh. Both source roles use the same CI checkout path `source`, target path `build-target`, helper path and command selection, in separate hosted jobs.

After the normal service lib/bin build, the exact captured core/service rlibs are used for five links, in the existing order:

1. Original ordinary Native driver.
2. Original ordinary wire driver.
3. Original ordinary Commands/request driver.
4. Existing Lua wire driver.
5. Existing Lua Commands/request driver.

The original ordinary driver remains SHA256 `3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6`; the Lua driver and all workload/script bytes are unchanged. All direct links retain their original O3/CGU1/ThinLTO/debug1 flags. No executable is run after linking. Normal dependency bytes are captured before and after each link; stale local producers, closure changes and unknown source identity cause failure.

The top manifest, ordinary controls manifest, preclean receipt, raw Cargo stream, raw compiler stderr, compiler-argument contract, stage logs and every executable are preserved by the outer artifact wrapper. `common.py` accepts only this exact source pair, this exact fourteen-file source set, these full feature rosters, and the new default-release profile. It does not accept the historical128 artifacts as a default-release comparison.

The copied `run.py` remains part of the established fourteen-file driver source identity; this artifact workflow does not call it. Any later TCP measurement must use the separately reviewed explicit-connection-budget adapter and a new measured-artifact plan. This package itself establishes no latency, throughput, memory or lifecycle result.

## Ownership, CI and failure retention

Each role has its own Ubuntu24.04 job, Cargo target and process groups. A matching dependency cache may be restored, but all repository-local producers are still explicitly cleaned and required fresh. The outer timeout remains 70 minutes within a 90-minute job; each inner stage has its inherited 60-minute timeout. There is no fallback to CGU128, no retry with different flags, and no timeout-driven claim of release acceptance.

The outer wrapper is a narrow derivative of the successfully executed 32bb wrapper. The unsupported main-builder branches are removed. The supported full-helper nested-process cleanup, signal escalation, after-reap absence checks and quiescent-only archival retain their prior semantics. Unknown ownership, missing stage identities, failed cleanup or forced killing prevents hashing or archiving potentially live build output. Top-level failure receipts remain available.

The workflow retains an identical copy inside the helper directory **and** at `.github/workflows/pr158-completion-service-artifacts-r1.yml`. The wrapper checks both copies and every frozen source pin before starting a build. The deployment manifest lists every required destination.

Locked dependency fetch stays a separate recorded CI step. The build-wrapper step uses `always() && !cancelled()` so a failed prerequisite can still produce a concrete failure receipt when the helper itself is available. No failed prior artifact is converted into a completed manifest.

## Resource feasibility and remaining gate

During preparation, root supplied new evidence that a separate default-profile global run completed its normal full build/correctness stage, including a Sync job's 12m51s build/correctness phase. That corrects the earlier uncertainty about whether a default-CGU1 attempt is feasible in this CI environment. It is not evidence that either new completion arm has built or passed: root is separately auditing that run's artifact/source/flags.

The successful 7b CGU128 record was independently read for historical scope: normal Cargo stage 788.354144769 seconds, complete artifact build 1083.335633856 seconds. Those128 durations are not a prediction of CGU1 resource cost. This new pair still requires its own real fresh default-profile CI run, exact compiler-argument/feature checks, independent correctness evidence, and later performance/lifecycle validation.

The existing d349 standard `release-correctness` workflow explicitly uses `SERVICE_CGU=...128`; its name alone is not proof of a default-CGU1 full-service gate. This package now supplies the distinct default-CGU1 artifact attempt requested by root. Any error, signal, resource failure or parser rejection will remain a failed/incomplete artifact with original evidence.
