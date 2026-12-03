# Reproduce on Linux x86_64

Frozen source 01927d9fb8b19c7429d279bd29315111f87b5611, tree 4184be87c207e0bc1b85041a0f8a239d72a22a7a, Cargo.lock SHA-256 9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02. Rust 1.100.0, LLVM 23.1.5, Edition 2024, repository locked release profile (thin LTO, one codegen unit, debug=1). Local controls ran on x86_64 Linux 6.6.114.1 WSL2, strace 6.13. Feature rejection only needs the installed i686 Rust standard library. No i686 service is run.

| Actual binary | SHA-256 | GNU Build ID |
|---|---|---|
| Candidate service | 5633124f3c9aad95c3659e974f3a6f128bb20ef4d5ae21f3cc4a93177ec5d915 | fd8d1e4a46564d61c3af121145154fd12bcd1d0b |
| Candidate opt-in probe | e0b4c3defa4a2eb95399872a08968053acc2020faae3011a05617cee5af374fe | 1e3fb5a60ab06d8488ceb4d5d85995dd1fe02fc8 |
| V production service | b342b370d9948f0dc4c11d6624cf5ce4b8260788de343e1bcf463728a6250fe9 | from V raw/v-elf.tar.gz, elfs/b-64 |
| 24011 auto-stream service | 19874f4f2cf30e11f39cfbc0cab4506c9e13c32d1f2143d3ced77f7bfe2e81ec | 3721321d2c00e951fdfd4ef247605f2dcaac4752 |

Use an isolated writable temporary directory. Set REPO to a full clone, A to this evidence directory, and T to a new work directory (all absolute). Original source refs are retained on the remote. strace must be permitted to observe its own children. Use a scratch copy of the fixture; the scripts verify its unchanged bytes. The measurements use the archived ELFs. Source paths, linker and compiler can affect the hash of a rebuild.

```sh
set -eu
git -C "$REPO" fetch origin refs/heads/audit/v-24009 refs/heads/evidence/24011-platform refs/heads/candidate/streaming-byte-recovery
(cd "$A" && sha256sum -c SHA256SUMS)
mkdir -p "$T"/candidate "$T"/prior "$T"/v "$T"/logs
tar xf "$A/measured.tar.xz" -C "$T/candidate"
V=0f8f3e1d25ae16a3134e957ab052d875e22be417
E=fead0e499d6968726c4178a46211d2a79c9187be
git -C "$REPO" show "$V:research/v-24009/raw/v-elf.tar.gz" | tar xz -C "$T/v" elfs/b-64
git -C "$REPO" show "$E:research/24011/measured.tar.xz" | tar xJ -C "$T/prior" nazo-state-server
git -C "$REPO" show "$V:research/v-24009/services.py" > "$T/v/services.py"
export PYTHONPATH="$T/v"
python3 "$A/route.py" "$T/v/elfs/b-64" "$T/candidate/nazo-state-server" "$T/prior/nazo-state-server" "$T/candidate/freeze_probe" "$T/candidate/fixture" "$T/logs"
python3 "$A/cross.py" "$T/v/elfs/b-64" "$T/candidate/nazo-state-server"
```

The checkpoint SHA-256 is 013ca6f6df61181b453b0a67fccafe098c1990b7c86d289029f21966e5e6a694. It is the identical binary fixture previously retained by U. The explicit probe prints timing fields as part of its inherited output format; the route control uses only its checked-key count. trace.tar.gz contains the actual syscall logs. Each service/probe ran in a separate process. Trace read counts include only reads on state.wal. Memory was also checked for journal/lock/checkpoint and sync activity across service startup and actual SET/GET.

To perform the source and compiler checks in a fresh worktree:

```sh
S=01927d9fb8b19c7429d279bd29315111f87b5611
B=1be418ac11b1df90e8291968b74f0a56ea16e70f
git -C "$REPO" worktree add --detach "$T/src" "$S"
cd "$T/src"
python3 tools/source_manifest.py check
git diff --exit-code "$B" "$S" -- crates/nazo-state-server src/store.rs src/store src/commit.rs Cargo.toml Cargo.lock
git diff --exit-code 8b23d5f6 "$S" -- src tests .github
export CARGO_TARGET_DIR="$T/target"
cargo build --release --locked -p nazo-state-server
cargo test --release --locked --features fixed-clock --test byte_reopen
rustup target add --toolchain 1.100.0 i686-unknown-linux-gnu
python3 "$A/platform.py"
git show db7302996670c8537c43ecd1a79d849cbf2383b3:research/stream-recovery-freeze/probe.rs > examples/freeze_probe.rs
cargo rustc --release --locked --features fixed-clock --example freeze_probe -- --cfg split_candidate
```

The probe source is review-only, SHA-256 23fd3052bf068a8878b92f7f89e15ef8949080d410e4391c58959b6ad3cb2c74. This file is added only to the disposable source after manifest verification. The push and PR workflows used the repository's existing CI. ci/ contains both run identities and four fault/service receipts from the push CI. This focused integration did not add a benchmark or rerun historical performance panels.
