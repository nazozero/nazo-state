# F integration receipt

The [build receipt](build.json) identifies the local Rust 1.100.0 Linux x86-64 build, the deployed ELF and the tests actually run. The source tree is frozen by the [repository manifest](../source-manifest.json). Use the SHA on the integration Draft PR. Baseline evidence elsewhere in this repository remains attributed to its original commit.

## Correctness

From the repository root on Linux, run the CI commands in [.github/workflows/ci.yml](../../../.github/workflows/ci.yml). These check an embedded memory-only build, the original native persistence policy, the complete workspace, the release service and all 26 accept/epoll controls. The service's Cargo TCP regressions cover binary inputs, multiplicity, connection order, refused transactions, precise deadlines, native oversized values and extreme native deadlines. The [base](f42-service-negative-base.log) and [dynamic predecessor](f42-service-negative-cand.log) both produced negative PTTL and TTL on the latter fixture.

Two additional controls used the same ELF delivered to the smoke panel. [The actual wire oracle](wire-correctness.jsonl) checked 315 key patterns per storage mode, all wire arities, over-limit rejection and byte-identical WAL after read-only requests. [The Sync fault receipt](sync-suffix.json) shows one complete original frame for each pipelined pair, MISCONF followed by EOF, and exact state after SIGKILL and reopen. These controls used private directories on the guest ext4 workspace volume. The sync interposer let the real fdatasync succeed before returning EIO.

For these commands, check out the historical refs locally. Place temporary Sync directories on the filesystem under test. The frozen helper sources can be reused directly without adding research dependencies to either crate.

```sh
candidate_root=$PWD
receipt="$PWD/docs/convergence/integration-evidence"
area=$(mktemp -d)
git worktree add --detach "$area/static" d7277dd69e06aa0a63a5c1ddb7aa4e4d6e60fd6a
git worktree add --detach "$area/panel" 34b21e22ab81428acd158a8cb513801427c473c4
research="$area/static/research/75-service"
panel="$area/panel/research/42-bounded-atomic-read"
cargo +1.100.0 build --workspace --release --locked
server="$candidate_root/target/release/nazo-state-server"
python3 "$panel/controls/wire.py" "$server" "$research"
cc -O2 -shared -fPIC "$research/round80/barrier80.c" -o "$area/barrier.so"
python3 "$receipt/verify_suffix.py" "$server" "$area/barrier.so" "$research"
```

## Fixed-work checks

The [wire panel](wire-smoke.jsonl) reuses the archived static inline executable whose SHA-256 starts with `bde85466`. Its service production inputs at `d7277dd6` match the repaired `fc14d56a` source. Each mode and arm ran two independent server processes in alternating order, each measuring four read cases at pipeline depth 32 with exactly 65,536 checked replies per case. Sync names the open store mode; the measured requests are reads. User and system process CPU are recorded for both server and client. Report ratios per pair.

| Mode and operation | Server CPU/op, integrated / static, repeats 1 and 2 | Throughput ratio, repeats 1 and 2 |
| --- | --- | --- |
| Memory GET | 1.205 / 0.995 | 0.751 / 1.096 |
| Memory single-key EXISTS | 1.723 / 0.821 | 0.540 / 1.182 |
| Memory two-key EXISTS | 0.658 / 0.916 | 1.320 / 1.073 |
| Memory eight-key EXISTS | 0.742 / 1.259 | 1.235 / 0.830 |
| Sync GET | 1.135 / 1.160 | 0.892 / 0.842 |
| Sync single-key EXISTS | 1.177 / 1.094 | 0.863 / 0.942 |
| Sync two-key EXISTS | 0.863 / 1.140 | 1.114 / 0.921 |
| Sync eight-key EXISTS | 0.905 / 1.007 | 1.012 / 0.995 |

On this build GNU `size` text was 1,525,772 B for the static baseline and 547,922 B for the integrated ELF. Whole file sizes include different debug information. The measurements here have two short observations per cell. Sync GET and single-key EXISTS need independent regression review. Several other cells changed rank across repeats. This check establishes neither a tail ranking nor a whole-engine performance gain.

```sh
cargo +1.100.0 build --release --locked --manifest-path "$research/Cargo.toml" --bin nazo-service-research
baseline="$research/target/release/nazo-service-research"
flock /tmp/nazo-state-round5-timing.lock python3 "$panel/service/small_panel.py" \
  --base "$baseline" --candidate "$server" --harness "$research" --out "$area/wire.jsonl" \
  --ops 65536 --rounds 2 --server-core 7 --client-core 8
```

The [native per-process results](native-smoke.csv) and [raw driver output](native-raw.jsonl) cover ordinary hits and static two-key transfers, one worker, 256 shards, 8,192 keys and 64-byte values. Each measured process ran 2,000,000 operations after 256,000 warmup operations and verified every key. Across the two pairs, integration / baseline CPU/op was 0.794 / 0.745 for reads and 0.961 / 0.856 for transactions. Each process chose its own randomized table seed. Elapsed measurement windows of 0.136–0.266 seconds and unsampled latency limit interpretation. The core inputs of this harness match the integrated core even though it predates the isolated final TTL protocol correction.

```sh
git worktree add --detach "$area/native-base" af3f425c13d345e168eddb91dec60ee53baee237
git show 39ce24bc:research/42-reviewed-finite-keys/fixed/make_driver.py > "$area/make_driver.py"
mkdir -p "$area/driver" "$area/native"
for arm in af integration; do
  if [ "$arm" = af ]; then tree="$area/native-base"; else tree="$candidate_root"; fi
  # Stage only the standalone acceptance workspace and the native inputs it consumes.
  cp -R "$tree/acceptance" "$area/driver/"
  cp -R "$tree/src" "$area/driver/"
  cp "$tree/Cargo.toml" "$tree/Cargo.lock" "$tree/README.md" "$tree/rust-toolchain.toml" "$area/driver/"
  # The workspace configuration also refers to the server member.
  if [ "$arm" = integration ]; then cp -R "$tree/crates" "$area/driver/"; fi
  python3 "$area/make_driver.py" "$area/native-base/acceptance/closed/main.rs" \
    "$area/driver/acceptance/closed/main.rs"
  CARGO_PROFILE_RELEASE_DEBUG=0 cargo +1.100.0 build --release --locked \
    --manifest-path "$area/driver/acceptance/Cargo.toml" --bin acceptance-closed
  cp "$area/driver/acceptance/target/release/acceptance-closed" "$area/native/$arm-bin"
done
python3 "$receipt/native_smoke.py" "$area/native"
```

The formal [U/V thresholds](../INTEGRATION.md#handoff-after-the-source-freeze) require independent processes, matched work and populated per-role tails. Historical timings, this smoke panel and a green CI run each answer a narrower question.
