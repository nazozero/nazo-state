#!/bin/bash
# Test-only reduced deadline directory exercises overflow without filling 524k slots.
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR
for name in "$@"; do
    source=$name
    if [ "$name" = exact ];then source="../sq6-x/$name";fi
    folder="control-$name"
    mkdir "$folder"
    tar -C "$source" -cf - --exclude='target*' . | tar xf - -C "$folder"
    dst="$folder"/src/byte_memory/table
    test "$(grep -c 'at, B::DEADLINE_LIMIT' "$dst/compact.rs")" = 1
    sed -i 's/at, B::DEADLINE_LIMIT/at, 1/' "$dst/compact.rs"
    echo '#[cfg(test)] impl Compact { pub(super) fn check_overflow_for_control(&self) -> bool {self.time.has_excess()} }' >>"$dst/compact.rs"
    cat control.rs >>"$dst/memory_tests.rs"
    (cd "$folder"; cargo test --locked --all-features -j5 -p nazo-state --lib -- removal_publication_matches_owners removal_observer_unwind_reports_committed_delta --test-threads=1) >out/control-"$name".log 2>&1
    grep -q '^test result: ok. 2 passed' out/"control-$name".log
done
