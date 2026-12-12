#!/usr/bin/env bash
# Run next to base/head/ship clones; inject only A's 12 tests and cfg(test) handoff.
set -euo pipefail
repo=$(git -C "$1" rev-parse --show-toplevel)
patch=b0ed86cabe24c761bcf6df81d4eba8b1385c0b78
git -C "$repo" diff "$patch^" "$patch" -- src/byte_memory/singleton_routing_tests.rs src/native/search/order/tests.rs > a-guards.diff
arms=(head)
if [[ -d ship ]];then arms+=(ship);fi
if [[ -d ledger ]];then arms+=(ledger);fi
if [[ -d carry ]];then arms+=(carry);fi
for a in "${arms[@]}";do
    t=guard-$a
    test ! -e "$t"
    git clone -q --no-checkout --local "$repo" "$t"
    git -C "$t" checkout -q --detach "$(git -C "$a" rev-parse HEAD)"
    (
        cd "$t"
        git apply ../a-guards.diff
        echo '#[cfg(all(test, feature = "search"))] pub(crate) mod singleton_routing_tests;' >> src/byte_memory/mod.rs
        if test "$a" != head;then
            sed -i '/pub(super) fn prepare(&self) -> Prepared.*{$/a\        #[cfg(all(test, feature = "search"))] super::singleton_routing_tests::before_write_lock(self);' src/byte_memory/usage.rs
        else
            sed -i '/pub(crate) fn write(&self) -> TableWrite.*{$/a\        #[cfg(all(test, feature = "search"))] super::singleton_routing_tests::before_write_lock(self);' src/byte_memory/usage.rs
        fi
        grep -n before_write_lock src/byte_memory/usage.rs
        cargo test --locked --lib -p nazo-state --all-features -- singleton_
    )
done
