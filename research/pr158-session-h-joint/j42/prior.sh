#!/bin/bash
# Separate test copies only. One constructor spelling adapted for H42.
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset CARGO_TARGET_DIR LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test ! -e direct
mkdir direct out
python3 -B ../identity.py ../acct43/anchor|cut -d" " -f2-|cmp - <(cut -d" " -f2- ../acct43/out/anchor.tree)
tar -C ../acct43/anchor --exclude='target*' -cf - .|tar -C direct -xf -
python3 -B change.py
d=direct/crates/nazo-state-server
rustfmt --edition 2024 --config skip_children=true "$d"/src/{resp,resp/inline,embedded}.rs "$d"/tests/embedded_commands.rs
python3 -B ../identity.py direct|tee out/prior.tree
grep -Fq '1996dabe9af40ebef54dc8a3763101055d5ed7eb' out/prior.tree
git get-tar-commit-id <prior.tar|grep -Fx ee55518f7e1826ff4da8a54ae9202e2cef74d566
tar -xf prior.tar -C direct
sed -i 's/Args::from_borrowed(/Args::Borrowed(/g' "$d"/src/resp/borrowed_args_tests.rs
printf '\n#[cfg(test)] mod argv_tests;\n' >> "$d"/src/embedded.rs
printf '\n#[cfg(test)] mod args_contract_tests;\n#[cfg(test)] mod borrowed_args_tests;\n' >> "$d"/src/resp.rs
(cd direct
export CARGO_TARGET_DIR="$PWD/target-extra"
cargo test -j 3 --locked -p nazo-state-server --lib -- argv_tests:: args_contract_tests:: borrowed_args_tests:: --test-threads=1 --nocapture) >out/extra-argv.log 2>&1
grep -oE 'ARGV_LAYOUT .*|test result: .*' out/extra-argv.log |tee out/argv.txt
echo 0 >proof.rc
