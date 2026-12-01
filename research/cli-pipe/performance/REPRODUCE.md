# Reproduce the CRLF compatibility performance screen

The independent result uses both exact Git objects ce9613752e4dcde5eaca050302e612e53300a7e2 and 0d1eb1797eabfb53162427b5aeb8112b48b63e57. On the study site, the two server binaries were rebuilt from Git archives in the same Docker Desktop Linux VM, with Rust 1.100.0, Edition 2024, release thin LTO, default randomized hashing and Memory mode. The normal network client and its fixed-work observer were reused from the previous C study. It uses the same one-ELF design for both arms. The container has CPU 4–9, and the complete client and server tree is constrained to CPUs 4–8 for every uninstrumented or instrumented TCP process. The archived CPU sample does not establish physical host exclusivity.

Prepare the source archives outside the container. The third archive supplies the common Stage83 acceptance client. The fourth supplies the harmless local server startup helper used for the call-count probe.

~~~sh
git archive --output=baseline.tar ce9613752e4dcde5eaca050302e612e53300a7e2 \
  Cargo.toml Cargo.lock rust-toolchain.toml README.md src crates
git archive --output=candidate.tar 0d1eb1797eabfb53162427b5aeb8112b48b63e57 \
  Cargo.toml Cargo.lock rust-toolchain.toml README.md src crates
git archive --output=harness.tar ce9613752e4dcde5eaca050302e612e53300a7e2 \
  Cargo.toml Cargo.lock rust-toolchain.toml README.md src crates acceptance
git archive --output=legacy.tar fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746 research/75-service/server_harness.py

docker run -d --name nazo-pipe-study --cpuset-cpus 4-9 --memory 8g \
  rust@sha256:6f14b2b4b278ec0d50aa1d69541c304ce0f95e0f6268487aa9924af1c2e9aebe sleep infinity
docker exec nazo-pipe-study sh -ec 'apt-get update -qq
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq python3 build-essential util-linux ca-certificates'
docker exec nazo-pipe-study mkdir -p /work/pipe80/{baseline,candidate,out} /work/harness /work/repo /work/legacy
~~~

If the host shell does not support brace expansion, pass the three paths individually to mkdir. Copy baseline.tar and candidate.tar to /work/pipe80, harness.tar and legacy.tar to /work, reusable patch_harness.py, patch_fixed.py, memory_panel.py to /work, and the other scripts, parser_probe.rs and cost82.c to /work/pipe80.

Run inside the container:

~~~sh
set -eu
cd /work
tar -xf harness.tar -C harness
tar -xf harness.tar -C repo
tar -xf legacy.tar -C legacy
(
  cd harness
  python3 ../patch_harness.py
  python3 ../patch_fixed.py
  CARGO_TARGET_DIR=/work/build-harness cargo build -j 4 --release --locked \
    --manifest-path acceptance/Cargo.toml --bin acceptance-closed
)
cd /work/pipe80
for arm in baseline candidate; do
  tar -xf "$arm.tar" -C "$arm"
  CARGO_TARGET_DIR="/work/pipe80/build-$arm" cargo build -j 4 --release --locked \
    --manifest-path "$arm/Cargo.toml" -p nazo-state-server
done
export PYTHONPATH=/work/repo/acceptance
taskset -c 4-9 python3 network.py
rustc --edition=2024 -Copt-level=3 -Clto=thin -Ccodegen-units=1 parser_probe.rs -o parser-probe
gcc -O2 -shared -fPIC cost82.c -o cost82.so
taskset -c 4-9 python3 diagnostics.py
python3 summarize.py --complete
~~~

Use fresh output directories and finish builds before timing. The network script emits a frozen plan with both ELF hashes, exact commands and environment receipts before the first run. Full raw per-process stdout and stderr remain in /work/pipe80/out/raw. The versioned output includes their hashes and compact metrics rather than full HDR vectors. The parser binary includes both exact decoders by file path. The only crate alias in it is the frozen MAX_READ_KEYS constant (64). It uses a counting allocator only in the diagnostic ELF. The call-count control uses the unchanged prior cost82.c interposer. Each armed process verifies exactly 8,192 complete GET responses with a binary key before the harness closes the socket. Those recorded call totals are diagnostics, outside the seven-metric network comparisons.

