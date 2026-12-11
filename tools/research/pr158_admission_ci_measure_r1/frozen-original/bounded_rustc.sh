#!/bin/bash
set -euo pipefail
compiler="$1"
shift
if [[ "$1" == --crate-name && "${2:-}" == nazo_state_server ]]; then
    export RUSTC_BOOTSTRAP=1
    exec "$compiler" "$@" -Zunstable-options -Zmir-opt-level=1 -Zinline-mir=no -Zfewer-names=yes --jobs-frontend=1 --jobs-backend=3
fi
exec "$compiler" "$@"
