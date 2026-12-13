#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR LD_PRELOAD H_COMPENSATION_COST
test "$(cat staged)" = 0
test ! -e out/screen.jsonl
date -u
case "$1" in
build)
    (cd test-scan; cargo test --locked -j4 -p nazo-state --lib --test byte_memory --test compact_refill --test ttl -- --test-threads=2) >out/control.log 2>&1
    grep "test result" out/control.log
    (cd scan; CARGO_TARGET_DIR="$PWD/target-direct" cargo build --locked --release -j4 -p nazo-state) >out/release.log 2>&1
    bash link.sh scan direct >out/scan.id
    libs=scan/target-direct/release/build
    rustc --edition=2024 -C debuginfo=1 -C opt-level=3 -C codegen-units=1 -C lto=thin watch8.rs \
        $(find "$libs" -name out -type d -printf '-Ldependency=%p\n'|sort -u) \
        --extern nazo_state="$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')" -o bin/w8-scan
    readelf -n bin/w8-scan|grep 'Build ID' >>out/scan.id
    sha256sum bin/* *.rs *.py *.md *.diff *.sh >out/links.txt
    echo 0 >built
    ;;
time)
    export H_INIT8=1 H_CORE=168
    test "$(cat built)" = 0
    for a in scan exact gap;do python3 -B identity.py "$a" |cmp - "out/$a.tree";done
    sha256sum --quiet -c out/links.txt
    for phase in watch direct;do
        if test "$phase" = watch;then name=watch;lines=264;else name=screen;lines=240;fi
        f=out/$name.jsonl
        test ! -e "$f"
        cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$name.before"
        python3 -B cases.py "$phase" exact,repeat,gap,scan >"$f"
        cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$name.after"
        test "$(wc -l <"$f")" = "$lines"
        sha256sum "$f"
        echo 0 >"done-$name";date -u
    done
    echo 0 >timed
    ;;
*) exit 2;;
esac
date -u
