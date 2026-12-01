# Reproduce U51 on the frozen integration candidate

The measurement source is `ce9613752e4dcde5eaca050302e612e53300a7e2`, tree `fe2861e3d4b7f3bc3c40deecf1aa9a2a5d17338b`. The commits on this evidence branch carry independent experiments. Always check out the candidate into a separate, clean directory so that evidence files are outside the candidate source check.

```sh
git clone https://github.com/nazozero/nazo-state.git candidate
cd candidate
git switch --detach ce9613752e4dcde5eaca050302e612e53300a7e2
git status --porcelain
python3 tools/source_manifest.py check
rustc +1.100.0 -vV
cargo +1.100.0 build --workspace --release --locked
sha256sum Cargo.lock acceptance/Cargo.lock docs/convergence/source-manifest.json target/release/nazo-state-server
```

The release SHA depends on the compiler, target, profile and build context. Each receipt identifies its actual executable. Local `0fbfb64d…` was rehashed in the executable file and actual live processes. Separate hosted Linux builds have their own identities. Native and service writes use the original strong ACK policy where selected.

## Original preregistered panels

Run `acceptance/accept.py build`, `acceptance/build_references.py`, `acceptance/accept.py plan`, `acceptance/accept.py run` and `acceptance/verify.py` from the candidate tree. The exact parameters are in the detached candidate's `docs/convergence/HANDOFF.md`. Set a new writable output directory for each campaign and keep data for durable runs on a real filesystem with space for the largest active WAL or AOF. The local CPU map is 2,3,4,5,6. The panel order in the default controller is observer, core, size, tuning, pipeline, open. The durable controller shares the same host coordination lock. Five repetitions and the locked workload matrix apply; observer has four blocks. `receipts/registered.json` identifies the original no-attempt durable plan on the full source volume and the data-volume plan that superseded it before a workload started.

Clean reference Git trees were checked out at Redis `215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2` and Valkey `d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef`. Local clones of these official trees supplied the original build script. Both used `make -j4 BUILD_TLS=no` with default jemalloc, before/after tracked checksums and runtime ELF hashes. Native Kevy uses the unmodified 7.0.0 crate with the locked core and persistence features. Its calls stay in-process.

## Deployed workloads and acknowledged recovery

The U51 workflows in this branch check out their candidate and driver independently. Their build commands, original attempts and exact raw artifacts remain in GitHub Actions. `u51-acceptance.yml` runs two independent one-hour deployments with fixed short admissions. `u51-recovery.yml` runs the original four-engine SIGKILL controller. `u51-arrivals.yml` runs a versioned payload oracle with one shared observer implementation on all deployment arms, and `u51-pressure.yml` reuses U51's existing probe. Run each workflow using the recorded immutable tool and candidate revisions. Each repeated panel uses new processes, never a restart to overwrite a previous ID.

For the ACK-crash archive, verify its SHA-256 from the registration receipt, unzip into a new directory, then inspect `crash/summary.json` and each case's writer stdout, ACK ledger, recovery stdout and receipt. The old one-hour `119000e5` record concerns an earlier executable. It contributes no measurements to this candidate.
