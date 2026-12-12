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
build hrep "$parent" hiobs hgate hisolate hrep
test "$(git -C hrep write-tree)" = acb649784db6ccf8244c1ce623b85bf9d1444ac5
python3 wirecheck.py hrep
(cd hrep
 cargo fmt --all -- --check
 CARGO_PROFILE_TEST_DEBUG=0 cargo test --locked -p nazo-state-server --lib -- replication::effects
 cargo check --locked --no-default-features -p nazo-state-server
 cargo clippy --locked --all-features -p nazo-state-server -- -D warnings)
(cd check-f1
 git apply --index ../hrep.diff
 test "$(git write-tree)" = 5b4d42b8c1b9b9e80ced85360de2a7bbbb43a21f
 python3 "$here/effect_oracle.py"
 export CARGO_PROFILE_TEST_DEBUG=0
 cargo test --locked -p nazo-state-server --lib -- replication::effects
 cargo test --locked -p nazo-state-server --test tcp -- protocol::diagnostics)
python3 "$here/effect_asm.py" hfinal hrep >effectasm4.txt
python3 "$here/effect_wire.py" check-f1 hfinal >effect4a.jsonl
ln -s hfinal bin/hnull
sed "s/('latest','joined')/('hrep',)/" logcheck.py >logcheck4.py
python3 logcheck4.py >logcheck4.jsonl
python3 panel2.py hfinal,hnull,hrep,main 1 0123467 >matrix4.jsonl
python3 "$here/effect_wire.py" check-f1 hrep >effect4b.jsonl
python3 panel2.py foundation,hpair,hrep 2 01234 >confirm4.jsonl
pr=f1b59373a5bdf80f66356704ddfb9b82a5a06b51
for kind in base shared exact;do
    git clone -q --local --no-checkout "$repo" "q5-$kind"
    (cd "q5-$kind"
     git -c advice.detachedHead=false checkout -q "$pr"
     if [[ "$kind" == shared ]];then git apply --index ../hisolate.diff;fi
     if [[ "$kind" == exact ]];then git apply --index ../value5.diff;fi
     git write-tree
     python3 "$here/tick_witness.py" "$kind"
     cat ../stamp.rs >>src/byte_memory/table/memory_tests.rs
     export CARGO_PROFILE_TEST_DEBUG=0
     cargo test --locked -p nazo-state --all-features --lib h_lru_crossing -- --nocapture
     cargo test --locked -p nazo-state --all-features --lib h_atomic_access_metadata)
done
build hsolo "$pr" hrep
build hstrict "$pr" hrep value5
build hclean "$pr" hrep hiobs
for a in hsolo hstrict hclean;do
    (cd "$a"
     export CARGO_PROFILE_TEST_DEBUG=0
     cargo fmt --all -- --check
     cargo test --locked -p nazo-state-server --lib --test diagnostics_families --test client_tracking --test client_replies --test embedded_commands --test command_routes
     cargo test --locked -p nazo-state-server --test tcp -- protocol::diagnostics
     cargo check --locked --no-default-features -p nazo-state-server
     cargo clippy --locked --all-features -p nazo-state-server -- -D warnings
     if [[ "$a" == hstrict ]];then cargo test --locked -p nazo-state --all-features --lib byte_memory::;fi)
    python3 wirecheck.py "$a"
done
ln -s foundation bin/ha5
sed "s/('latest','joined')/('hsolo','hclean','hstrict')/" logcheck.py >logcheck5.py
python3 logcheck5.py >logcheck5.jsonl
python3 "$here/effect_wire.py" check-f1 hsolo hclean hstrict >effect5.jsonl
python3 panel2.py main,foundation,ha5,hsolo,hclean,hstrict 1 0123467 >matrix5.jsonl
if [[ ${H_PROFILE:-0} == 1 ]];then
    sed "s/^arms=.*/arms=('hsolo','hstrict')/" clocks.py >clocks5.py
    python3 clocks5.py >clocks5.jsonl
fi
python3 "$here/effect_asm.py" hsolo >effectasm5.txt
# A's isolated control uses an exact f1b59373 rebuild, without H changes.
build prf1 "$pr"
build alayout 8655c235fb4ce9f28a8f139874507d5dadfe3644
for a in prf1 alayout;do
    python3 wirecheck.py "$a"
    (cd "$a"
     export CARGO_PROFILE_TEST_DEBUG=0
     python3 "$here/layout_oracle.py" "$a"
     cargo test --locked -p nazo-state-server --lib -- nested_observation_restores_visibility_on_cancel_and_unwind
     cargo test --locked -p nazo-state-server --test tcp -- protocol::diagnostics
     cargo test --locked -p nazo-state-server --no-default-features --lib -- nested_observation_restores_visibility_on_cancel_and_unwind
     git restore --worktree -- crates/nazo-state-server/src/diagnostics.rs)
done
ln -s prf1 bin/nullf1
sed "s/('latest','joined')/('prf1','alayout')/" logcheck.py >loglayout5.py
python3 loglayout5.py >loglayout5.jsonl
python3 panel2.py prf1,nullf1,alayout 1 01234 >layout5.jsonl
for a in foundation prf1 hsolo hclean hstrict alayout main;do
    echo "$a"
    sha256sum "bin/$a"
    size -A "bin/$a"|awk '$1==".text"||$1==".rodata"||$1==".data.rel.ro"{print $1,$2}'
    objcopy -O binary --only-section=.text "bin/$a" /dev/stdout|sha256sum
done >text5.txt

# Client tracking, default binaries and a separate cancellation oracle.
if [[ ${H_PROFILE:-0} == 1 ]];then
    sed "s/^arms=.*/arms=('main','prf1','hclean')/" clocks.py >clocks6.py
    python3 clocks6.py >clocks6.jsonl
    python3 clocks6.py --events >events6.jsonl
    mkdir post5
    (cd post5
     for p in bin client libsample.so;do ln -s "../$p" "$p";done
     python3 ../run.py profile main,prf1,hclean 1 01236 2 >post5.jsonl
     python3 ../symbols.py *.pc >post5.txt
     python3 "$here/ledger6.py" >ledger6.jsonl)
fi
build lone "$pr" read6
build hread "$pr" hrep hiobs read6
for a in lone hread;do
    python3 wirecheck.py "$a"
    (cd "$a"
     export CARGO_PROFILE_TEST_DEBUG=0
     cargo fmt --all -- --check
     cargo test --locked -p nazo-state-server --lib --test diagnostics_families --test client_tracking --test client_replies --test embedded_commands --test command_routes
     cargo test --locked -p nazo-state-server --test tcp -- protocol::diagnostics
     cargo check --locked --no-default-features -p nazo-state-server
     cargo clippy --locked --all-features -p nazo-state-server -- -D warnings
     cargo test --locked --no-default-features -p nazo-state-server --lib -- completion_tests)
done
for a in prf1 hread;do
    git clone -q --local --no-checkout "$repo" "q6-$a"
    (cd "q6-$a"
     git -c advice.detachedHead=false checkout -q "$pr"
     if [[ "$a" == hread ]];then git apply --index ../hrep.diff ../hiobs.diff ../read6.diff;fi
     git write-tree
     cat "$here/read_cancel.rs" >>crates/nazo-state-server/src/client/tracking/completion_tests.rs
     CARGO_PROFILE_TEST_DEBUG=0 cargo test --locked -p nazo-state-server --lib h_read_only_its_own_ticket)
done
python3 "$here/tracking6.py" >tracking6.jsonl
ln -s hclean bin/null6
python3 panel2.py prf1,lone,hclean,null6,hread,main 1 0123467 >matrix6.jsonl

# A frozen integration tree, separate short gate after 48934461629.
build af7 a7e2092a81bf037e620a57199e7b5548bf0eb1a3
test "$(git -C af7 write-tree)" = 7699717eef8f64fdcf05433f547844e15a84476a
python3 wirecheck.py af7
sed 's/("prf1","lone","hclean","hread")/("prf1","af7")/' "$here/tracking6.py" >tracking7.py
python3 tracking7.py >tracking7.jsonl
test "$(wc -l <tracking7.jsonl)" = 12
ln -s hclean bin/null7
python3 panel2.py main,prf1,hclean,null7,af7 1 0123467 >matrix7.jsonl

if [[ ${H_PROFILE:-0} == 1 ]];then
    sed -e "s/^arms=.*/arms=('hclean','af7')/" -e "s/^    for op in .*/    for op in ('mget',):/" clocks.py >count7.py
    python3 count7.py
    python3 count7.py --events
    for a in hclean af7;do
        nm -SC "bin/$a" |grep -E ' [tT] (<nazo_state::byte_memory::ByteStore>::read_many_borrowed|<nazo_state_server::session::Session>::pause_barrier|nazo_state_server::resp::bulk_array_version$|nazo_state_server::engine::execute_inner::<nazo_state_server::database::Database<nazo_state::byte_memory::ByteStore)'|awk '!s[$1]++'|cut -c1-130|sed -n '1,5p'
    done
fi
# A clock only. Do not combine with af7.
build ac8 82c87a2a51c78733aeb5a6c7b14debfdd67259d0
test "$(git -C ac8 write-tree)" = 017e912ee0368fdd91a52c9cea992774e418883e
python3 wirecheck.py ac8
python3 "$here/check8.py" prf1 ac8
ln -s prf1 bin/null8
python3 panel2.py prf1,null8,ac8 1 01234 >matrix8.jsonl

# One narrow MGET4 confirmation. The order and noise rules are in results/gate9.txt.
ln -s hclean bin/sameh9
ln -s af7 bin/samea9
python3 panel2.py hclean,af7,sameh9,samea9 4 2 >matrix9.jsonl
# screen9.py reads the committed results/matrix9.jsonl next to the script.
