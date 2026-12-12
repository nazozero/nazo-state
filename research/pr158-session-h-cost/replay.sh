#!/usr/bin/env bash
# Start in an empty directory on Linux x86_64. No actions against remotes or the live tree.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
export RUSTUP_TOOLCHAIN=1.100.0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR CARGO_PROFILE_RELEASE_LTO CARGO_PROFILE_RELEASE_CODEGEN_UNITS
old=18ac31ce42226e04e32a0f32d15d85aecbcce5af
parent=efd5aa92c5e9ad20d27065c62de9636de919d609
mkdir bin
for f in client.rs native.py logcheck.py sample.rs clock.rs events.rs nested.rs run.py wirecheck.py compare.py summary.py symbols.py clocks.py; do
    git -C "$repo" show "$old:research/pr158-session-h/$f" >"$f"
done
cp "$here"/{panel2.py,race.rs,stamp.rs,view.rs} .
python3 - "$here" <<'PY'
import json,sys,pathlib
for k,v in json.loads((pathlib.Path(sys.argv[1])/'controls.json').read_text()).items():
    pathlib.Path(k+'.diff').write_text(v)
PY
build() {
    local a=$1 sha=$2
    shift 2
    git clone -q --local --no-checkout "$repo" "$a"
    (cd "$a"
     git -c advice.detachedHead=false checkout -q "$sha"
     for p in "$@";do git apply --index "../$p.diff"; done
     git write-tree
     cargo build --locked --release -p nazo-state-server
     cp target/release/nazo-state-server "../bin/$a")
    sha256sum "bin/$a"
    readelf -n "bin/$a" | grep 'Build ID'
}
build main 6b95449d493b72690265a5ec23ec0c7dcad1bf8e
build fresh bbf4bf8bc3e8bc0b1d346f44b79352cefddc9c68
build foundation "$parent"
for a in hiobs htick hgate hlane;do build "$a" "$parent" "$a";done
build htotal "$parent" hiobs htick hgate
ln -s foundation bin/repeat2
rustc -O --edition 2024 client.rs -o client
python3 wirecheck.py fresh foundation hiobs htick hgate htotal hlane
for a in foundation htotal hlane;do
    (cd "$a"
     cat ../stamp.rs >>src/byte_memory/table/memory_tests.rs
     cat ../nested.rs ../race.rs >>crates/nazo-state-server/src/diagnostics.rs
     CARGO_PROFILE_TEST_DEBUG=0 cargo test --locked -p nazo-state --all-features --lib h_atomic_access_metadata
     CARGO_PROFILE_TEST_DEBUG=0 cargo test --locked -p nazo-state-server --lib -- h_concurrent_clear_and_publish nested_observation_restores_visibility_on_cancel_and_unwind
     git restore --worktree -- src/byte_memory/table/memory_tests.rs crates/nazo-state-server/src/diagnostics.rs)
done
python3 panel2.py main,fresh,foundation,repeat2,hiobs,hgate,htick,htotal,hlane 1 01234567 >matrix2.jsonl
for a in repeat2 hiobs hgate htick htotal hlane;do echo "$a"; python3 compare.py matrix2.jsonl foundation "$a";done
if [[ ${H_PROFILE:-0} == 1 ]];then
    for x in events clock sample;do
        rustc -O --edition 2024 --crate-type cdylib "$x.rs" --extern libc="$(find foundation/target/release -name 'liblibc-*.rlib' -print -quit)"
    done
    sed "s/^arms=.*/arms=('foundation','htick','htotal','hlane','hiobs','hgate')/" clocks.py > clocks2.py
    python3 clocks2.py >clocks2.jsonl
    python3 clocks2.py --events >events2.jsonl
    python3 run.py profile foundation,htotal,hlane 1 012 3 >costs2.jsonl
    python3 symbols.py {foundation,htotal,hlane}-*-16-16-64-0.pc >costs2.txt
fi

python3 asm2.py foundation hiobs htick hgate htotal hlane >asm2.jsonl
sed "s/('latest','joined')/('foundation','htotal','hlane')/" logcheck.py > logcheck2.py
python3 logcheck2.py >logcheck2.jsonl
bash "$here/embedded2.sh"
python3 panel2.py foundation,repeat2,htotal 6 45 >long2.jsonl
python3 panel2.py fresh,foundation,htotal 2 0123 >confirm2.jsonl
build hpair "$parent" hiobs hisolate
build hfinal "$parent" hiobs hgate hisolate
build hcut "$parent" hiobs hgate hisolate hcut
python3 wirecheck.py hpair hfinal hcut
sed "s/('latest','joined')/('hpair','hfinal')/" logcheck.py >logcheck3.py
python3 logcheck3.py >logcheck3.jsonl
sed -e 's/for a in foundation htick;/for a in hfinal;/' -e 's/foundation,htick 6 > embedded2/foundation,htick,hfinal 6 > embedded3/' "$here/embedded2.sh" >embedded3.sh
bash embedded3.sh
python3 panel2.py main,fresh,foundation,repeat2,hpair,hfinal 1 01234567 >matrix3.jsonl
cp "$here/cut.py" .
python3 cut.py >cuts.jsonl
python3 asm2.py hfinal hpair hcut >asm3.jsonl
if [[ ${H_PROFILE:-0} == 1 ]];then
    sed "s/^arms=.*/arms=('hfinal','hpair')/" clocks.py >clocks3.py
    python3 clocks3.py >clocks3.jsonl
    python3 clocks3.py --events >events3.jsonl
fi
(cd hfinal
    cargo fmt --all -- --check
    cargo check --locked --no-default-features -p nazo-state-server
    cargo clippy --locked --all-features -p nazo-state-server -- -D warnings
    export CARGO_PROFILE_TEST_DEBUG=0
    cargo test --locked -p nazo-state --all-features --lib byte_memory::
    cargo test --locked -p nazo-state-server --lib --test diagnostics_families --test client_tracking --test client_replies --test embedded_commands --test command_routes
    cat ../stamp.rs >>src/byte_memory/table/memory_tests.rs
    cat ../nested.rs ../race.rs >>crates/nazo-state-server/src/diagnostics.rs
    cargo test --locked -p nazo-state --all-features --lib h_atomic_access_metadata
    cargo test --locked -p nazo-state-server --lib -- h_concurrent_clear_and_publish nested_observation_restores_visibility_on_cancel_and_unwind
    git restore --worktree -- src/byte_memory/table/memory_tests.rs crates/nazo-state-server/src/diagnostics.rs)
git clone -q --local --no-checkout "$repo" check-f1
(cd check-f1
 git -c advice.detachedHead=false checkout -q f1b59373a5bdf80f66356704ddfb9b82a5a06b51
 for p in hiobs hgate hisolate; do git apply --index "../$p.diff"; done
 test "$(git write-tree)" = 513795b78a998ea0fd4bdd63c60a51a64ac37c9a
 export CARGO_PROFILE_TEST_DEBUG=0
 cargo test --locked -p nazo-state-server --lib -- completion_tests turn_admission_tests
 cargo test --locked -p nazo-state-server --test tcp -- protocol::diagnostics)
python3 "$here/pause.py" check-f1 hpair hfinal >pause3.jsonl
