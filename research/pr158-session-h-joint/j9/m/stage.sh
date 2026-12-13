#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
mkdir -p out
sha256sum -c - <<<"d85ef34c0057a59095f8a9bd4de3998b0e9f3b0f9b063ff04c69e35f018fb755  anchor.diff"
for a in "$@";do
    mkdir "$a"
    tar xf ../sq6-r1/head.tar.gz -C "$a"
    (cd "$a";git apply ../../sq6-r1/control.diff;git apply ../../sq6-a/overlay.diff;git apply ../anchor.diff)
    python3 -B ../sq6-a/identity.py "$a" |grep -F 'a4387d5361a698272c43b8545a69048b13a14a55 0e2f5a79d792839ac2d9ed0a2ff3c9a352840adf a11a71c3ba44b6b0da5b1b14b336c277360ac038'
    case $a in
        anchor) ;;
        read) python3 -B ../sq6-p/pull.py "$a";;
        catalog) python3 -B identity_verb.py "$a";;
        combine) python3 -B ../sq6-p/pull.py "$a";python3 -B identity_verb.py "$a";;
        *) exit 2;;
    esac
    (cd "$a";rustfmt --edition 2024 --config skip_children=true crates/nazo-state-server/src/{client.rs,diagnostics.rs,session/info.rs})
    python3 -B ../sq6-a/identity.py "$a" | tee out/"$a".tree
done
for f in diagnostics.rs session/info.rs;do cmp "read/crates/nazo-state-server/src/$f" "../sq6-p/pull/crates/nazo-state-server/src/$f";done
