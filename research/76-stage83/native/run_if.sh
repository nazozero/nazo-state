set -eu
d=/workspace/nazo-stage83-native
cd "$d"
export CARGO_HOME="$d/cargo" RUSTUP_HOME="$d/rustup"
export PATH="$CARGO_HOME/bin:$PATH" CARGO_BUILD_JOBS=4
for mode in active base; do
    checkout=$([ "$mode" = active ] && echo active || echo baseline)
    mkdir "$d/if-$mode"
    git -C "$checkout" archive HEAD | tar -x -C "$d/if-$mode"
    git -C "$checkout" rev-parse HEAD > "$d/if-$mode/source-id.txt"
    mkdir "$d/if-$mode/acceptance/interfaces"
    cp if-input/iface.rs "$d/if-$mode/acceptance/interfaces/main.rs"
    cp if-input/adapter.rs if-input/wire.rs "$d/if-$mode/acceptance/interfaces"
    printf '\n[[bin]]\nname = "interfaces"\npath = "interfaces/main.rs"\n' >> "$d/if-$mode/acceptance/Cargo.toml"
    flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 build --offline --locked --release --manifest-path "$d/if-$mode/acceptance/Cargo.toml" --bin interfaces --target-dir "$d/build-if-$mode"
done
python3 stage_if.py
