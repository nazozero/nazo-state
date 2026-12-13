#!/bin/bash
# Independent iqu reproduction. Run after the last solo25 client has stopped.
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR
if [ "$1" = build ];then
    test ! -e out
    sed '/^mkdir coarse$/,$d' stage.sh >anchor.sh
    bash anchor.sh
    cp ../visit/{clock_control.rs,lru.rs,many.rs} .
    sed -n '/^(cd ..\/sq6-q/,$p' gate.sh >count.sh
    bash -eu -o pipefail count.sh
    libs=anchor/target-builtin/release/build
    rustc --edition=2024 -C opt-level=3 -C codegen-units=1 pilot.rs --extern libc="$(find "$libs/libc" -name 'liblibc-*.rlib'|head -1)" -o pilot
    sha256sum pilot pilot.rs >out/pilot.id
    taskset -c 144 ./pilot >out/pilot.jsonl
    bash stable.sh
    grep -q ' 75e65c80a9044fedb91ba505484113e3cbda616c 0c7bfa4fe1e33f82e7f5501cbaed55262a96ada6 a11a71c3ba44b6b0da5b1b14b336c277360ac038' out/stable.tree
    echo 0 >built
else
    test "$1" = time
    sed -e 's/built cw gated/built gated/g' -e 's/coarse stable/stable/g' -e 's/coarse,stable/stable/g' -e 's/assert n==21/assert n==14/' time.sh >solo-time.sh
    bash solo-time.sh
fi
