#!/usr/bin/env bash
set -euo pipefail

# Run from the repository root in a Linux container with CPUs 0–3.
study=$(cd "$(dirname "$0")" && pwd)
base=726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63
out=$(mkdir -p "${1:?results directory}" && cd "$1" && pwd)
git archive "$base" > "$out/base.tar"

for mode in main components cmac solo; do
  src="$out/$mode-source"
  mkdir -p "$src"
  tar -xf "$out/base.tar" -C "$src"
  python3 "$study/prepare.py" "$src"
  case "$mode" in
    main) script=run.sh ;;
    components)
      python3 "$study/prepare_components.py" "$src"
      script=run_components.sh
      ;;
    cmac)
      tar -xf "$out/base.tar" -C "$src" src/store.rs
      python3 "$study/prepare_cmac.py" "$src" "$study/keyed_cmac.rs"
      cp "$study/cmac/Cargo.lock" "$src/acceptance/Cargo.lock"
      script=run_cmac.sh
      ;;
    solo)
      tar -xf "$out/base.tar" -C "$src" src/store.rs
      python3 "$study/prepare_solo.py" "$src"
      script=run_solo.sh
      ;;
  esac
  (
    cd "$src"
    export CARGO_TARGET_DIR="$out/$mode-target"
    taskset -c 0,1 cargo +1.100.0 build -j2 --release --locked \
      --manifest-path acceptance/Cargo.toml --bin native-read
    bash "$study/$script" "$src" "$out/$mode"
  )
done

python3 "$study/summarize.py" "$out/main"
python3 "$study/summarize_diagnostics.py" "$out/components" components
python3 "$study/summarize_diagnostics.py" "$out/cmac" cmac
python3 "$study/summarize_solo.py" "$out/solo"
cc -O2 -Wall -Wextra "$study/pmu.c" -o "$out/pmu"
taskset -c 0 "$out/pmu" > "$out/main/pmu.txt"
