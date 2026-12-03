# Reproduction and provenance

The package is rooted at research/24011. SHA256SUMS covers the files in this delivery except itself. original/SHA256SUMS is the manifest for U's *full* Library ZIP. This directory preserves just the report, the relevant original rows, driver and environment. Verify the full 82-entry list at the root of the original extraction. Its two original hot ELFs can also be recognized by platform-elf.json.

| Source | SHA-256 |
|---|---|
| U Library Nazo-State-PR100-U-Review.md | a74c17a3f8e6f67804c6b1fd15ac1aa24f9dae507f04ee5f26868c07ba0d5079 |
| U Library Nazo-State-PR100-U-Evidence.zip | 933c6cc2083547b9ee15d4aef3c07866d75e317574e9e8590c867ee407f672db |
| final Linux x86_64 service | 19874f4f2cf30e11f39cfbc0cab4506c9e13c32d1f2143d3ced77f7bfe2e81ec |
| final Linux x86_64 U driver | 75f4c03ab64a48f19ea8bbdb561cac0351664cf95236c520406587f5f398018b |

Both final executables are in measured.tar.xz. Their GNU Build IDs are 3721321d2c00e951fdfd4ef247605f2dcaac4752 and d0fcfe944e3d2576443425ad7e4358d7ea994eb3. Build logs include the exact compiler. Source manifest verification and both GitHub CI runs completed. The PR workflow checks GitHub's temporary merge ref, the push workflow checks the branch commit. See push-ci.json and pr-ci.json.

On x86_64 Linux in a new work area with Rust 1.100.0, Python 3 and GNU binutils, set AUDIT to this evidence directory and U to the unpacked U archive. Repo refers to a complete Git clone with the V audit ref fetched. Paths /platform24011 and /review below are inside a disposable container. Use an empty build directory.

```sh
git -C repo fetch origin refs/heads/audit/v-24009
git -C repo diff --stat e9531b91 8b23d5f6
git -C repo diff --exit-code e9531b91 8b23d5f6 -- Cargo.lock Cargo.toml src/durable.rs src/durable src/journal.rs tests crates
git -C repo worktree add --detach /platform24011/tree 8b23d5f6
(cd /platform24011/tree && python3 tools/source_manifest.py check)
mkdir -p /review/tests
V=0f8f3e1d25ae16a3134e957ab052d875e22be417
git -C repo show "$V:research/v-24009/services.py" > /review/tests/services.py
for n in 0 1; do git -C repo show "$V:research/v-24009/raw/count$n.wal" > /review/tests/count$n.wal; done
cd /platform24011/tree
export CARGO_TARGET_DIR=/platform24011/target
cargo build --locked --release -p nazo-state-server
cargo test --locked --release --features fixed-clock,persistence --test byte_reopen
PYTHONPATH=/review/tests python3 "$AUDIT/platform64.py"
cp "$AUDIT/original/u_control.rs" examples/u_control.rs
cargo rustc --locked --release --features fixed-clock --example u_control -- --cfg split_candidate
cd "$AUDIT"
sha256sum -c SHA256SUMS
python3 summarize.py
mkdir -p /platform24011/measured
tar xf measured.tar.xz -C /platform24011/measured
python3 platform_elf.py "$U/build/base/target/release/examples/u_control" "$U/build/split/target/release/examples/u_control" /platform24011/measured/u_control
```

Local ELF build differences, such as embedded source paths or linker identity, must retain their own hashes. On disk, services.py only supplies V's existing conformance helpers. The 20 output rows compare the specified acceptance, value, error and post-open file bytes. The four inherited integration tests are recorded separately. No cross-target qualification is implied.

interim/ retains results obtained before the owner changed the scope, on the withdrawn e834f020 implementation. Its original harness paths refer to the historical author/V container. The interim measured binaries are identified by SHA in panel-env.json; no interim binary is included in the new-candidate archive. The original production and old-candidate recovery ELF package, compatibility receipts, prior CIs and V's minimum WALs stay at their original repository commits.
