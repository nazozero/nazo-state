#!/bin/bash
# Disjoint from timed release paths; assert runtime source matches for tests
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
unset CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
mkdir -p out
for a in "$@";do
    test ! -e "test-$a"
    mkdir "test-$a"
    ar=fixed
    if [ "$a" = leaf ]; then ar=head; fi
    tar xf "../sq6-r1/$ar.tar.gz" -C "test-$a"
    (
      cd "test-$a"
      src=crates/nazo-state-server/src
      case "$a" in
        leaf) git apply ../../sq6-r1/control.diff;;
        thread) git apply ../oracle9.diff; git hash-object "$src/diagnostics/cpu.rs";;
        owner) python3 -B ../resident.py .;;
        front) python3 -B ../front9.py;;
        fixed) :;;
        *) exit 1;;
      esac
      if [[ "$a" == owner || "$a" == front ]]; then
        rustfmt --config skip_children=true --edition 2024 "$src"/{diagnostics.rs,lib.rs,embedded.rs,session.rs,diagnostics/cpu.rs}
        diff -qr "$src" "../$a/$src"
      fi
      if [ "$a" = owner ];then
        cp ../binding_tests.rs "$src/diagnostics/"
        printf '\n#[cfg(test)]\nmod binding_tests;\n' >> "$src/diagnostics.rs"
      fi
      sha256sum Cargo.lock "$src/diagnostics.rs" "$src/diagnostics/cpu.rs"
      cargo test --locked -j6 -p nazo-state-server --lib --test tcp --test embedded_commands -- diagnostics:: client::clock_tests:: memory_expiration_and_ttl_reads_preserve_frequency wire_and_binary_commands_accept_the_same_wide_and_streamed_requests native_and_command_clients_use_the_same_bytes_and_script_libraries --test-threads=1
      cargo test --locked -j6 -p nazo-state-server --test diagnostics_families -- --test-threads=1
    ) >"out/correct-$a.log" 2>&1
    grep -E 'test result:|FAILED' "out/correct-$a.log"
done
