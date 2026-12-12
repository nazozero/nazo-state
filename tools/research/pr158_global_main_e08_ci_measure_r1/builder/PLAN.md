# Exact main versus e08 normal-build baseline, source r1

This packet prepares two independent normal builds. It does not execute a product, a benchmark, Cargo, rustc, a workflow, or a remote publication. The root agent owns review and execution. No result is accepted in advance.

## Exact product identities

| Role | Commit | Tree | Ordinary surfaces |
| --- | --- | --- | --- |
| main | 6b95449d493b72690265a5ec23ec0c7dcad1bf8e | 6892a9461443f7a5b9253d6e0a927e259284e4df | Native, TCP, TCP4 |
| e08 | e08ec3a4984c6d04eddd08bce13f3b87a95b2f20 | 882c9214b327023a414b7ddd898910a3977a2c79 | Native, TCP, TCP4, Commands, Request |

The product checkout is named `source` in both matrix jobs; helpers live in the same `harness` spelling and Cargo target in `build-target`. Neither role aliases a tests-only common commit or a later candidate. The actual before/after Git head, tree, dirty and untracked state remain recorded.

Main has no EmbeddedCommands API. No Commands driver is compiled for main, and no Native implementation is substituted for that missing API. The historical main source has no server build script; its actual service producer roster must be exactly lib and bin. E08 must retain build-script, lib, and bin.

## Default features, separately required

Main Cargo enables its core dependency defaults plus fixed-clock: core `default,fixed-clock,persistence`, service `[]`. Its declared core default list is empty; the marker itself is still an actual Cargo feature. Main's server Cargo.toml declares only the unused research-uring feature.

E08's server defaults enable all nine optional capabilities and the default marker: `cluster,default,json,lua,probabilistic,replication,search,sentinel,timeseries,vector`. Its default service dependency union selects core `fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector`, with core default-features=false as checked in.

Both roles use the unchanged command `cargo build --release --offline --locked --message-format=json-render-diagnostics -p nazo-state-server --lib --bin nazo-state-server -vv`. No feature flags or codegen overrides are added. These two whole dependency graphs intentionally differ. Each graph must satisfy its own exact source contract; the checker never removes feature labels, collapses dependency variants, or requires false cross-source equality.

## Actual normal-build evidence

The implementation derives from the published and actually exercised normal builder at 5b4afb358b394deaa8f6109aa6690a7026f46c91, tools/research/pr158_zero_generation_r4_service_build_r1. The previous source/role labels are replaced, expected features are selected by the exact commit, and main omits the unavailable Commands/Lua link targets.

The checked-in release profile must equal O3/ThinLTO/CGU1/debug1. Rust must be the fixed 1.100.0 compiler commit. The helper retains one successful Cargo JSON stream, every actual compiler-artifact, every actual local producer, and the complete normal rlib/shared-library path and body identities. Every repository-local producer, including patched Lua packages in e08, must actually be fresh after the recorded complete local preclean.

The three actual verbose rustc invocations must be exactly core lib, service lib, and service bin. The existing strict O3/CGU1/debug1/ThinLTO checks remain, along with rejection of target CPU/features, changed release checks or panic mode. This derivative additionally checks the actual rustc feature cfg list against the role-specific Cargo row expectation. A library may carry linker-plugin-lto bitcode for the final ThinLTO binary, as in the reviewed original.

Before and after every driver link the entire captured normal library identity map is checked again. Source and helper hashes are checked again before publication. The complete normal artifact multiset is validated per role, including profiles, target paths, local producer freshness and the exact service target roster. Retained build evidence is sufficient for a later read-only ZIP/tar/body audit; unretained transitive rlib bodies must not be falsely described as rehashed by that later audit.

## Driver and ELF contracts

The shared ordinary driver remains the exact 19,037-byte source with SHA256 `3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6`, fetched from the fixed e08 tools/redis_compat/pr158_performance directory. The old original builder is imported only for its identity function; its Cargo build implementation is not executed.

Main links only original control-native-driver and control-wire-driver against its one normal service closure, producing three product/driver ELF files including server. Its controls-manifest exposes Native/TCP/TCP4 only. Its top-level Lua manifest has only the server record and no Lua surfaces; the preserved Lua runner explicitly refuses this main role.

E08 preserves the existing five link commands and six ELF outputs: server; original control-native, control-wire, control-commands; frozen Lua wire and commands drivers. The eleven Lua workload/driver/runner/source-pin inputs carried over from the reviewed builder remain byte-for-byte unchanged. Their presence in this source packet is not a claim that main implements Lua.

All driver flags retain O3/CGU1/ThinLTO/debug1, no CPU specialization. No product or driver is launched by this build helper. Actual ELF hashes, archive checksums, build durations and normal closure counts remain future results, not fabricated source metadata.

## Why these fresh builds are necessary

The A main-memory artifact remains historical evidence: run 48827667082, artifact 16550829399, ZIP 252766716 bytes, SHA256 d9477f2337cad9da34e9f1e8c51391ade99924fcfb25aa9d99e203282f74c805. Its exact main source and normal release profile are useful. However, A's driver is a different 20,682-byte source, SHA256 6a05532aa542c83ee93558849e6ef6da8796f946fc56fa36d52541a5f56a2185. The framework retained only its three directly linked rlibs and removed its owned target before measurement, leaving no proven complete transitive library closure from which to relink the original 3be driver. Its source path spelling also differs. This packet does not mix that older ELF/driver pair into the new matched contract.

The recent published artifact inventory and known normal builders were checked. Completion and Worker use d349-derived products; Zero, Admission, LRU, Memory route and compiled-body use tests-only common or candidate commits; G TS and D demand sources remain based on 7b. None is the exact bare e08 identity above. The survey is bounded evidence, not an assertion that every possible old artifact was enumerated. E08 Native-only and service CGU128 artifacts are explicitly excluded from this normal full-service baseline.

## Process and failure contract

The reviewed build stage supervisor, CI parent supervisor, quiescence checks, archive selection and raw failure retention are unchanged. A reaped leader is never signalled again through its numeric process group. Unknown nested cleanup forbids traversal, hashing and archiving of possibly live output; only the top-level failure receipt is retained. No profile fallback, weaker timeout, retry, product smoke, or measurement is added.

The workflow uses Ubuntu 24.04, verifies its actual glibc 2.39 environment, pins the exact two product refs, runs jobs=1 with local preclean, and preserves either complete raw build evidence or explicit failure. The root must review this source before publishing the workflow. This package alone does not authorize a performance conclusion or any PR acceptance.
