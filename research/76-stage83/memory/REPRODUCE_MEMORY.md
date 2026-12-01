# Stage83 Memory RESP2 reproduction

Candidate ce9613752e4dcde5eaca050302e612e53300a7e2 and repaired-service baseline fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746 were rebuilt in detached worktrees. Neither worktree was changed. The candidate source-manifest check passed 130 paths. Both programs are measured through real loopback RESP2 using the same acceptance client. Redis 8.12.0 and Valkey 9.2.1 are built by the frozen accept-build helper with upstream sources and default jemalloc. The receipt stores their exact commits, before-build tracked-tree SHA-256s, command, toolchain and binary hashes. The compact export retains each accepted effective configuration; the full source receipt and per-attempt HDR records are in the container.

Run from a fresh Linux directory containing the three stage83 Python scripts. On this site the directory was /workspace/nazo-stage83-memory. Install build-essential and pkg-config when absent and install Rust1.100.0. A previous official-build attempt failed because make was absent; use a fresh output directory after installing it. The scripts have no runtime timeouts adjusted in response to comparative results.

~~~sh
set -eu
ROOT=$PWD
export CARGO_HOME="$ROOT/.cargo" RUSTUP_HOME="$ROOT/.rustup"
export PATH="$CARGO_HOME/bin:$PATH"
curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.100.0 --no-modify-path
git init -q repo
git -C repo remote add origin https://github.com/nazozero/nazo-state.git
git -C repo fetch --no-tags origin ce9613752e4dcde5eaca050302e612e53300a7e2 fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746
git -C repo checkout --detach ce9613752e4dcde5eaca050302e612e53300a7e2
git -C repo worktree add --detach ../legacy fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746
(cd repo && python3 tools/source_manifest.py check)
CARGO_TARGET_DIR="$ROOT/build-new" cargo +1.100.0 build -j 4 --locked --release -p nazo-state-server --manifest-path repo/Cargo.toml
CARGO_TARGET_DIR="$ROOT/build-old" cargo +1.100.0 build -j 4 --locked --release --bin nazo-service-research --manifest-path legacy/research/75-service/Cargo.toml
(cd repo && python3 acceptance/build_references.py --output "$ROOT/refs-good")
mkdir harness
git -C repo archive HEAD Cargo.toml Cargo.lock README.md rust-toolchain.toml src crates acceptance | tar -x -C harness
(cd harness && python3 ../patch_harness.py)
CARGO_TARGET_DIR="$ROOT/build-harness" cargo +1.100.0 build -j 4 --locked --release --bin acceptance-closed --manifest-path harness/acceptance/Cargo.toml
export PYTHONPATH="$ROOT/repo/acceptance"
python3 memory_panel.py plan --output "$ROOT/campaign-v2"
python3 memory_panel.py run --output "$ROOT/campaign-v2"
python3 audit_memory.py "$ROOT/campaign-v2"
python3 summarize_memory.py "$ROOT/campaign-v2" "$ROOT/export"
~~~

The copied acceptance harness adds a launch path for the two Nazo binaries and wire EXISTS, PEXPIRE renewal and exact INCR options. Its INCR mode reuses the integer generator and per-key net-delta oracle but emits one INCR and applies only +1 for the selected key. PEXPIRE renewal verifies every PTTL is positive and within the requested horizon. It preserves F's request client, sampling, final dataset oracle, resources, CPU attribution and verification. Native workloads and production sources aren't edited. The normal timed stage and the latency stage have separate processes; all attempts use a 0.35 s warmup. Run with no parallel builds or other benchmarks on the guest. Each attempt locks the inherited timing lock, checks each response, validates the final full dataset and revalidates HDR counts and values before publishing the row.

cnb-hom had CPUs 95 through 102 in its inherited affinity; this plan uses 95,96,98,100,102 (distinct reported core IDs), with a quota of 800000/100000. All processes including server and client inherit the same allowlist. Change the preregistered CPUS to the local allocation before a new campaign. The environment file records physical exclusivity and inaccessible ancestor quota as unknown. There is no formal claim about walls and clocks on a different host.

TCP timings include encoding, network, service, decode, response observations and any scheduler wake time. No independently paced producer or actual client FIFO timestamp was measured in this capacity panel. Pipeline batch latency is measured once per complete batch, with that batch count qualifying its own P99.9; commands are counted for throughput and CPU. Only safely-live TTLs are tested; server maintenance implementations differ. Lifecycle CPU is RUSAGE_CHILDREN through complete child exit, which includes the reaped server, setup and teardown; it divides by measured operations and is kept separate from steady-window CPU. Peak RSS/PSS samples are of all live deployment processes at paired sampling points. The shared operation matrix has no wire transaction, insert-only, delete-only or expiry-boundary claim.

A prior plan (SHA-256 in memory-identities.json) attempted one candidate process. That process produced a complete raw oracle/HDR record. The Python runner had a stale metadata variable and emitted no accepted row. v2 corrects only that metadata capture, freezes a new plan and retains the original candidate stdout digest and path. No exposure, order, profile or data changed after observing the failed capture.

The single-rate real-producer/FIFO appendage uses the built fc14d56a service-load tool without changing its protocol or clocks. Use it after the capacity panel and its audit. The 95/96/98/100/102 roles are pinned separately in this panel, with two workers. It measures only independent ordinary 64 B GET at 60k/s for 2.5s. This is a distinct successful-read diagnostic, not a substitute for either formal scheduled-response CPU or U's longer tests.

~~~sh
CARGO_TARGET_DIR="$ROOT/build-old" cargo +1.100.0 build -j 4 --locked --release --features bench --bin service-load --manifest-path legacy/research/75-service/Cargo.toml
python3 memory_open.py --output "$ROOT/open-control"
python3 summarize_memory_open.py "$ROOT/open-control" "$ROOT/export"
~~~
