#!/usr/bin/env bash
set -euo pipefail
a=$1; flavor=$2; root=${3:-$a}
libs="$root"/target-"$flavor"/release/build
rustc --edition=2024 -C debuginfo=1 -C opt-level=3 -C codegen-units=1 -C lto=thin usage_live.rs $(find "$libs" -name out -type d -printf '-Ldependency=%p\n'|sort -u) --extern nazo_state="$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')" -o "bin/live-$a"
sha256sum "bin/live-$a"
