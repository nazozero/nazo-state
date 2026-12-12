#!/usr/bin/env bash
# Rebuild only the requested panel. Rebuild ELF identities are always local.
set -euo pipefail
repo=$(git -C "$1" rev-parse --show-toplevel)
tools=$(cd "$(dirname "$0")" && pwd)
study=$3
case "$study" in
 j2) variants='directory scope bound'
     tcp=composed,self,directory,scope,bound
     large=$tcp;short=$tcp;events=composed,directory,bound,scope,cpuOff;;
 j3) variants='directory flat tickA paired bank lazylog'
     tcp=composed,self,flat,tickA,paired,bank,lazylog
     large=composed,self,flat,tickA,directory;short=$tcp,directory
     events=composed,flat,directory,tickA,paired,bank,lazylog;;
 *) exit 2;;
esac
test ! -e "$2"
mkdir -p "$2"/{bin,j1/tcp/bin}
cd "$2"
mkdir -p "$study"
export RUSTUP_TOOLCHAIN=1.100.0 H_CORE=168
for f in events.rs sample.rs;do
    git -C "$repo" show "18ac31ce42226e04e32a0f32d15d85aecbcce5af:research/pr158-session-h/$f" >"$f"
done
for f in run.py arun.py alink.sh memory_wire.py;do
    git -C "$repo" show "8a6f777ec8c89c9632d41f7483a1a2297e66872e:research/pr158-session-h-embedded/$f" >"$f"
done
git -C "$repo" show 'f0afb579e1f6cbc8f200f729de229ac10ab45716:tools/research/pr158_native_put_entry/driver.rs' >adriver.rs
cp "$tools"/controls/{sessions.rs,sessions_link.sh,session_panel.py,pcmap.py,cmdpc.py} .
cp "$tools"/j1/tcp/{client.rs,run.py,panel2.py} j1/tcp/
(cd j1/tcp;rustc --edition 2024 -O client.rs -o client)
for a in composed $variants;do
    git clone --local --no-checkout -q "$repo" "$a"
    git -C "$a" checkout -q --detach 3737fc35c8efe0d2ec1b2baa2989c8ba59e11959
    if test "$a" != composed;then
        phase=$study; if test "$a" = directory;then phase=j2;fi
        git -C "$a" apply --index "$tools/$phase/$a.diff"
    fi
    tree=$(git -C "$a" write-tree)
    grep -q "\"arm\": \"$a\", \"tree\": \"$tree\"" "$tools/$study/release.jsonl"
    (cd "$a";sha256sum Cargo.lock;cargo fmt --all -- --check
     cargo test --locked -p nazo-state-server --lib --test embedded_commands -- --test-threads=1
     CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -p nazo-state-server)
    ln -s "../../../$a/target-builtin/release/nazo-state-server" "j1/tcp/bin/$a"
    bash alink.sh "$a" builtin commands
    bash sessions_link.sh "$a" builtin commands
done
ln -s composed j1/tcp/bin/self
(cat events.rs;echo;cat "$tools/controls/ru_extra.rs") >hru.rs
for name in hru sample;do
    rustc --edition 2024 -O --crate-type cdylib "$name.rs" --extern libc="$(find composed/target-builtin/release -name 'liblibc-*.rlib' -print -quit)"
done
ln -s ../libhru.so j1/libhru.so
ln -s ../../libsample.so j1/tcp/libsample.so
sha256sum bin/* j1/tcp/bin/* j1/tcp/client >"$study/linked.txt"
sed "s/actual='head-builtin' if arm=='aa'/actual='composed-builtin' if arm=='self'/" arun.py >joint-arun.py
taskset -c 168-175 python3 -B memory_wire.py composed $variants >"$study/wire.jsonl"
python3 -B session_panel.py counters "$events" 1 >"$study/events.jsonl"
if test "$study" = j3;then
    cp "$tools"/controls/{observe_wire.py,slowbench.py,jmachine.py} .
    python3 -B jmachine.py composed $variants >j3/machine.jsonl
    taskset -c 168-175 python3 -B observe_wire.py composed flat tickA paired bank lazylog >j3/oracle.jsonl
fi
if test "$study" = j2;then
    python3 -B pcmap.py composed >j2/pcmap.jsonl
    python3 -B session_panel.py cpu composed,self,cpuOff,histOff 6 >j2/options.jsonl
    python3 -B "$tools/panel.py" j2 "$tcp" options
fi
(cd j1/tcp;python3 -B panel2.py "$tcp" 1 01234567) >"$study/service.jsonl"
python3 -B session_panel.py short "$short" 6 >"$study/short.jsonl"
python3 -B session_panel.py large "$large" 6 >"$study/large.jsonl"
api=$(echo "$tcp" | tr ',' '\n' |sed '/^self$/!s/$/-builtin/'|paste -sd, -)
python3 -B joint-arun.py "$api" commands,request 6 0.5 get,set,mixed20 >"$study/api.jsonl"
python3 -B "$tools/report.py" "$study" "$tcp" 01234567 1
python3 -B "$tools/panel.py" "$study" "$short" short
python3 -B "$tools/panel.py" "$study" "$large" large
python3 -B "$tools/panel.py" "$study" "$tcp" api
if test "$study" = j3;then
    python3 -B slowbench.py j1/tcp composed,self,lazylog formal >j3/slow.jsonl
    python3 -B "$tools/slowreport.py" j3 composed,self,lazylog
fi
