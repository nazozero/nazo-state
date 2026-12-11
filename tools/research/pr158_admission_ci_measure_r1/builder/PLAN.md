# Admission R3 bounded TCP turn: normal checked-in O3 / CGU1 service artifacts

This source-only kit prepares two independent artifact-build jobs for one exact source pair. Root reviews and publishes it. This workflow runs no test ELF, server, driver, allocation observer, or timed workload. A successful artifact build is not performance acceptance and does not update or merge PR #158.

## Exact source pair

| Role | Public source commit | Exact Git tree | Locally checked equivalent |
|---|---|---|---|
| parent | `d504efec7a429511fa7094a7eac15f0ec21d88a9` | `6953a83216733b544dfe80acae2cbf00c867d031` | `171bcde004ad324292e02e90a79b2973cc2cbcd7` |
| admission | `dff1b5af5e8619265f215ffd06c7012e63384b06` | `c364cd0dd784c4e203f24eaecb0b6c735acc139d` | `2f4253e17b2fd4082cb753eef8b50dfc146f45b4` |

The historical starting PR source is `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`. The common arm is identified by its own commit and tree; it is not relabelled as that PR source. The common arm contains the seven frozen R3 wire oracles (the Lua case remains feature gated) and test registration. The candidate contains only the bounded TCP admission-turn production change and source-manifest metadata. The R3 correction retains the BLPOP registration/retirement/resume/tail-write assertions under WRITE pause and separately requires ALL pause to defer wire UNPAUSE. It does not change product pause semantics.

No Lua cache-key, worker-affinity, accounting, completion, or zero-generation candidate is stacked. The other new independent service-build kit is not an accepted source in this kit. No third role or placeholder is permitted.

The public IDs and trees come from root's frozen publication receipt, copied into `product-publication.json`. Those public commit objects were not in the local repository during preparation; this author independently verified the listed local Git objects have exactly those trees. CI must independently verify its actual public HEAD, tree, and clean status before building. This is not a fresh remote-object audit by this author.

Root reports that each pair's Engine CI completed all 16 jobs successfully. That is separate reported correctness evidence, not a result produced by this helper or a substitute for this pair's fresh normal-release build. This kit does not reinterpret the previous failed R1/R2 admission common tests or the old Worker oracle gate. It contains no Worker-specific oracle selector.

## Normal release and actual compiler contract

The exact reviewed normal builder comes from `completion-service-build-r1`; it is also the normal-build basis of `worker-affinity-service-build-r1`. Only source identities, role/path labels, and explanatory plan text change. The fourteen source names remain identical. Eleven driver, script, runner, panel, smoke and original-pin files remain byte for byte identical. `build.py`, `common.py`, and outer `ci-build.py` invert exactly to the template after undoing the recorded identity/label replacements. The workflow likewise inverts to the template after its explicit role/ref/name/path/cache labels are restored.

The checked-in release contract is Rust 1.100.0, compiler `0ef1bc386059596dada8fb65b50425aab2ea637a`, O3, ThinLTO, debuginfo 1, codegen-units 1 for both Native and service. Cargo jobs remain 1. There is no service CGU override, CPU target specialization, panic-abort change, or enabled release-check override. Builder kind: `single-normal-cargo-admission-turn-e08-default-r1`.

Each role runs exactly one normal Cargo service closure:

```text
cargo build --release --offline --locked --message-format=json-render-diagnostics   -p nazo-state-server --lib --bin nazo-state-server -vv
```

The inherited builder records and validates the actual three fresh first-party rustc invocations: Native lib, service lib, service bin. Each must carry O3/CGU1/debug1. Libraries may use Cargo's link-time bitcode command; the service binary must use ThinLTO. Actual argv, complete stderr and SHA, and the original normal compiler-artifact stream are retained. Test artifacts, stale local producers, different source/features/profile, or unknown identities reject the build.

The Cargo.toml, service Cargo.toml and Cargo.lock bytes are unchanged from e08 in both local source trees. The exact normal full-service feature closure is unchanged:

- Native: `fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector`.
- Service: `cluster,default,json,lua,probabilistic,replication,search,sentinel,timeseries,vector`.

Native has no artificial default marker in this dependency closure. Feature markers and dependency multiplicity are preserved; no normalization hides a capability difference.

## Original five links and future measurements

Before normal Cargo build, the helper obtains locked offline metadata, cleans every repository-local producer in its owned target, and requires every such producer to be fresh. A dependency cache is permitted, but cannot substitute stale local source artifacts. Both matrix jobs use the same `source` checkout path, `build-target` path, helper path and flags, on separate Ubuntu24.04 runners.

After Cargo succeeds and its normal closure is captured, the same five driver links run in the same order:

1. Original ordinary Native driver.
2. Original ordinary wire driver.
3. Original ordinary Commands/request driver.
4. Existing Lua wire driver.
5. Existing Lua Commands/request driver.

The ordinary source is SHA256 `3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6`; the Lua driver is SHA256 `9ec8f36dd7d9a2afc2b126ee5a8bb0745189a5ec392c2033f5c82e7afbb93f66`. All script bodies, digests, drivers, flags, workload definitions and link selection remain exact. The core and service rlibs and full captured normal dependency identities are checked before and after every link. No binary is executed.

Raw stage logs, compiler commands, normal/preclean/control/top-level manifests, dependency identities and all six executables (one server, five drivers) are retained. The original `run.py` remains one of the frozen fourteen sources but this workflow never invokes it. Later timing must use a separately frozen artifact-bound plan and the already reviewed explicit connection-budget adapter; this kit supplies no throughput, P99, CPU, RSS, allocation, pause-latency or lifecycle result.

## Process ownership and publication

All process-launch, timeout, signal, after-reap absence, nested-cleanup and failure-archival logic is unchanged from the template. A stage only signals its still-unreaped owned leader/group. The outer wrapper requires successful wait and group-absence proof before traversing, hashing or archiving build output. Unknown ownership retains only the top-level failure receipt. No global PID scan, retry with different flags, or claimed success after a failed build is added.

Ubuntu24.04 and GLIBC2.39 assertions, compiler identity, 70-minute outer / 60-minute stage / 90-minute job limits, separate locked fetch step, jobs1, normal Cargo profile and five links remain unchanged. No build or workflow helper has been imported or executed by the source-kit author.

The identical workflow is published at the helper path and `.github/workflows/pr158-admission-turn-service-artifacts-r1.yml`; the wrapper verifies both copies plus all source pins before starting. `deployment.json` and `publication-files.json` give exact root-owned publication mapping. The only Engine CI workflow change excludes this kit's own research branch from its push trigger; pull_request/workflow_dispatch and every Engine job remain byte-identical. Product source is never modified by these publication rows.

All source review is static. Actual build manifests, profile/closure validation, independent correctness evidence and full adverse-case end-to-end measurements are still separate gates. A build success must not be presented as accepting either candidate.
