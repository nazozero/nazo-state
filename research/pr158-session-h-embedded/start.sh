set -eu
a=$1;mode=$2
cd "$a"
export CARGO_TARGET_DIR="$PWD"/target-"$mode"
date -u;git write-tree;sha256sum Cargo.lock
case "$mode" in
 builtin) cargo build -j10 --locked --release -p nazo-state-server ;;
 direct) cargo build -j8 --locked --release -p nazo-state ;;
esac
date -u
find "$CARGO_TARGET_DIR"/release -name 'libnazo_state-*.rlib'
echo complete
