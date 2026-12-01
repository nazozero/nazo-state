#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 2 ]]; then
    echo "usage: bash reproduce.sh LOCAL_GIT_REPOSITORY NEW_OR_EMPTY_OUTPUT" >&2
    exit 2
fi
repro_dir=$(cd -- "$(dirname -- "$0")" && pwd -P)
source_repo=$(cd -- "$1" && pwd -P)
mkdir -p -- "$2"
out=$(cd -- "$2" && pwd -P)
if [[ -n $(find "$out" -mindepth 1 -maxdepth 1 -print -quit) ]]; then
    echo "output directory must be empty: $out" >&2
    exit 2
fi
base=af3f425c13d345e168eddb91dec60ee53baee237
fix=f65cb176e60cd5606b6dc28b0423d1c6422a6fa8
for rev in "$base" "$fix"; do
    test "$(git -C "$source_repo" rev-parse --verify "$rev^{commit}")" = "$rev"
done
rustc +1.100.0 -Vv >"$out/toolchain.txt"
cargo +1.100.0 -V >>"$out/toolchain.txt"
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
for arm in base fix; do
    if [[ $arm == base ]]; then
        rev=$base
        expected_sha=42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053
        export EXPECT_EARLY_PROGRESS=0
        early=false
    else
        rev=$fix
        expected_sha=0f1018bd55e54236e7c801525fba64e83c69344e3b292ee4c901b19072e970b3
        export EXPECT_EARLY_PROGRESS=1
        early=true
    fi
    tree="$out/$arm"
    mkdir "$tree"
    git -C "$source_repo" archive "$rev" Cargo.toml Cargo.lock rust-toolchain.toml src tests README.md | tar -x -C "$tree"
    (cd "$tree" && echo "$expected_sha  src/store.rs" | sha256sum -c -)
    export CARGO_TARGET_DIR="$out/target-$arm" NAZO_TEST_DIRECTORY="$out/cases-$arm"
    mkdir "$NAZO_TEST_DIRECTORY" "$tree/examples"
    cp "$repro_dir/reject_progress.rs" "$tree/tests/reject_progress.rs"
    manifest="$tree/Cargo.toml"
    args=(--locked --manifest-path "$manifest" --features persistence)
    cargo +1.100.0 test "${args[@]}" --test reject_progress -- --nocapture >"$out/$arm-progress.log" 2>&1
    for result_blocks in false true; do
        grep -Fq "result_blocks=$result_blocks committed_and_checkpointed_before_release=$early" "$out/$arm-progress.log"
    done
    for case_name in escape_memory escape_durable owned_or_external; do
        cp "$repro_dir/borrow/$case_name.rs" "$tree/examples/"
        log="$out/$arm-$case_name.log"
        if cargo +1.100.0 run "${args[@]}" --example "$case_name" >"$log" 2>&1; then
            test "$case_name" = owned_or_external
        else
            test "$case_name" != owned_or_external
            grep -Fq 'lifetime may not live long enough' "$log"
        fi
    done

    # Append only to the temporary source, after verifying the clean public API.
    cat >>"$tree/src/store.rs" <<'RS'

#[cfg(test)]
mod rejected_cleanup_control {
    use super::{Change, Store, TxError};
    use std::cell::Cell;
    #[test]
    fn rejected_transaction_unlocks_before_dropping_changes_and_result() {
        use std::rc::Rc;

        struct Probe(Box<dyn Fn()>);
        impl Drop for Probe {
            fn drop(&mut self) {
                (self.0)();
            }
        }

        let store = Rc::new(Store::<u64, Probe>::with_shards(0, 1));
        let unlocked_drops = Rc::new(Cell::new(0));
        let probe = || {
            let store = Rc::downgrade(&store);
            let unlocked_drops = Rc::clone(&unlocked_drops);
            Probe(Box::new(move || {
                if store.upgrade().unwrap().shards[0].0.try_read().is_some() {
                    unlocked_drops.set(unlocked_drops.get() + 1);
                }
            }))
        };
        let rejected = store.transact(
            [1, 2],
            |_| ([Change::set(probe()), Change::Delete], probe()),
            |_, _| Err(()),
        );
        assert!(matches!(rejected, Err(TxError::Commit(()))));
        assert_eq!(unlocked_drops.get(), 2);
    }
}
RS
    log="$out/$arm-guard.log"
    if cargo +1.100.0 test "${args[@]}" --lib store::rejected_cleanup_control::rejected_transaction_unlocks_before_dropping_changes_and_result -- --exact >"$log" 2>&1; then
        test "$arm" = fix
        grep -Fq '1 passed; 0 failed' "$log"
    else
        test "$arm" = base
        grep -Fq 'left: 0' "$log"
        grep -Fq 'right: 2' "$log"
    fi
    echo "$arm: verified public interleaving, borrow contracts and nonblocking Drop observations"
done
