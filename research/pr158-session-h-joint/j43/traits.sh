#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
for arm in "$@";do
    libs="$arm"/target-builtin/release/build
    paths=()
    while read -r p;do paths+=(-L "dependency=$p");done < <(find "$libs" -name out -type d|sort -u)
    rustc --edition=2024 --crate-name observer_traits --crate-type lib --emit=metadata "${paths[@]}" --extern nazo_state_server="$(find "$libs/nazo-state-server" -name 'libnazo_state_server-*.rlib')" -o "out/$arm-traits.rmeta" - <<'RS'
use nazo_state_server::EmbeddedConnection;
fn need<T: Send+Sync>(){}
pub fn traits(){need::<EmbeddedConnection<'_, '_>>();}
RS
    echo "$arm Send+Sync"
done
