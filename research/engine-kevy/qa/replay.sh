#!/usr/bin/env bash
set -euo pipefail

qa=$(cd "$(dirname "$0")" && pwd)
repo=$(git rev-parse --show-toplevel)
candidate=22eaa49923faa7a34523a95a8ee98c4964da17a1
before=2e725f98cb84be82e27a05c4b59621288e55a550
runner=720036c53340fba254305dccbda3e878772e297b
fixture=284f1bad69a230b2be27b42e7272f3d406a1f60e
prefix=docs/convergence/21102/evidence/qa

mkdir "${1:?new output directory}"
out=$(realpath "$1")
data=${2:-$out/data}
mkdir -p "$data"
data=$(realpath "$data")
mkdir "$data/inherited" "$data/candidate-wide" "$data/parent-wide" "$out/runner" "$out/before"
git -C "$repo" cat-file -e "$fixture^{commit}"
git -C "$repo" worktree add --detach "$out/source" "$candidate"
git -C "$repo" archive "$runner" "$prefix/run.py" "$prefix/duplicate_model.rs" "$prefix/large_owned.rs" \
    | tar -x -C "$out/runner"
git -C "$repo" archive "$before" | tar -x -C "$out/before"

export CARGO_TARGET_DIR="$out/target"
export NAZO_TEST_DIRECTORY="$data/inherited"
(
    cd "$out/source"
    cargo +1.100.0 test -j2 --release --locked --offline --all-features
) > "$out/release-tests.log" 2>&1
python3 "$out/runner/$prefix/run.py" --mode all --source "$out/source" \
    --sha "$candidate" --fixture-repo "$repo" --data-root "$data/inherited" --out "$out/inherited"

cp "$qa/wrap_owners.rs" "$qa/wide_wal.rs" "$out/source/tests/"
cp "$qa/wide_wal.rs" "$out/before/tests/"
(
    cd "$out/source"
    NAZO_INDEX_QA_DATA="$data/candidate-wide" cargo +1.100.0 test -j2 --release --locked --offline \
        --all-features --test wrap_owners --test wide_wal -- --nocapture --test-threads=1
) > "$out/wide-candidate.log" 2>&1
(
    cd "$out/before"
    NAZO_INDEX_QA_DATA="$data/parent-wide" cargo +1.100.0 test -j2 --release --locked --offline \
        --all-features --test wide_wal -- --nocapture --test-threads=1
) > "$out/wide-before.log" 2>&1

cmp "$data/candidate-wide/state.wal" "$data/parent-wide/state.wal"
sha256sum "$data/candidate-wide/state.wal" "$data/parent-wide/state.wal" > "$out/wide-wal-sha.txt"
