#!/usr/bin/env bash
# From a full repo containing both measured source objects. Never overwrite a run.
set -euo pipefail
repo=$(git -C "$1" rev-parse --show-toplevel)
tools=$(cd "$(dirname "$0")" && pwd)
test ! -e "$2"
mkdir -p "$2"/j1/tcp/bin
cd "$2"
export RUSTUP_TOOLCHAIN=1.100.0
for x in base:6b95449d493b72690265a5ec23ec0c7dcad1bf8e composed:3737fc35c8efe0d2ec1b2baa2989c8ba59e11959; do
    a=$(cut -d: -f1 <<<"$x")
    git clone --local --no-checkout -q "$repo" "$a"
    git -C "$a" checkout -q --detach "$(cut -d: -f2 <<<"$x")"
    (cd "$a";git write-tree;sha256sum Cargo.lock
     CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --release --locked -j10 -p nazo-state-server)
    ln -s "../../../$a/target-builtin/release/nazo-state-server" "j1/tcp/bin/$a"
done
ln -s composed j1/tcp/bin/self
cp "$tools"/j1/tcp/{client.rs,run.py,panel2.py} j1/tcp/
(
 cd j1/tcp
 rustc --edition 2024 -O client.rs -o client
 sha256sum client bin/{base,composed,self}
 python3 -B panel2.py base,composed,self 1 01236 > ../service.jsonl
)
python3 -B "$tools/report.py" j1 base,composed,self 01236 1
test "$#" -ge 3 || exit 0
# Optional diagnostics, separate from ordinary release timing.
for f in events.rs sample.rs;do
    git -C "$repo" show "18ac31ce42226e04e32a0f32d15d85aecbcce5af:research/pr158-session-h/$f" >"$f"
done
for f in run.py arun.py alink.sh memory_wire.py;do
    git -C "$repo" show "8a6f777ec8c89c9632d41f7483a1a2297e66872e:research/pr158-session-h-embedded/$f" >"$f"
done
git -C "$repo" show 'f0afb579e1f6cbc8f200f729de229ac10ab45716:tools/research/pr158_native_put_entry/driver.rs' >adriver.rs
mkdir -p bin
bash alink.sh composed builtin commands
cp "$tools"/controls/{ru_tcp.py,cmdpc.py} .
cp "$tools"/j1/profile1.py j1/
python3 -B memory_wire.py composed >j1/wire.jsonl
(cat events.rs;echo;cat "$tools/controls/ru_extra.rs") >hru.rs
for name in hru sample events;do
    rustc --edition 2024 -O --crate-type cdylib "$name.rs" --extern libc="$(find composed/target-builtin/release -name 'liblibc-*.rlib' -print -quit)"
done
ln -s ../libhru.so j1/libhru.so
ln -s ../../libsample.so j1/tcp/libsample.so
export H_CORE=168
sed -e "s/'libevents.so'/'j1\\/libhru.so'/" -e "s/'5Q',os.pread(fd.fileno(),40/'10Q',os.pread(fd.fileno(),80/" arun.py >ru.py
python3 -B ru.py composed-builtin commands,request 1 events get,set,mixed20 >j1/rusage.jsonl
python3 -B arun.py composed-builtin commands,request 1 events get,set,mixed20 >j1/events.jsonl
python3 -B ru_tcp.py base composed >j1/netru.jsonl
python3 -B cmdpc.py composed >j1/cmprofiles.jsonl
(cd j1 && python3 -B profile1.py base composed >profiles.jsonl)
