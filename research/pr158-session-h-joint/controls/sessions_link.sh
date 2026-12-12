set -euo pipefail
a=$1; mode=$2
type=${3:-native}
libs="$a"/target-"$mode"/release/build
arg=()
if [[ "$type" == commands ]];then
 arg+=(--cfg embedded_commands --extern nazo_state_server="$(find "$libs"/nazo-state-server -name 'libnazo_state_server-*.rlib')")
fi
rustc --edition=2024 -C debuginfo=1 -C opt-level=3 -C codegen-units=1 -C lto=thin sessions.rs $(find "$libs" -name out -type d -printf '-Ldependency=%p\n'|sort -u) --extern nazo_state="$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')" --extern libc="$(find "$libs/libc" -name 'liblibc-*.rlib'|head -1)" "${arg[@]}" -o "bin/sessions-$a-$mode"
sha256sum "bin/sessions-$a-$mode"
readelf -n "bin/sessions-$a-$mode" | grep 'Build ID' || echo 'no build ID'
