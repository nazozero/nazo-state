# 在两个冻结源码上复验 G1

使用 Linux x86_64、Rust 1.100.0、Edition 2024、Python 3、C 编译器、findmnt、可执行的临时目录与可写的 ext4 数据目录。服务器需要回环套接字及可读的 /proc。预先缓存两个 Cargo.lock 所列的 crates。下例中 G 是本目录，F、C 是两份干净的 detached Git checkout，B 是全新的绝对路径工作目录，DATA 是单独的 ext4 临时目录。第一次并行编译曾遇到编译器 SIGKILL，所列重跑使用一个 Cargo 编译任务和两个独立 target 目录。发布的测试二进制身份由 identity.json 记录。

```bash
set -eu
: "${G:?}" "${F:?}" "${C:?}" "${B:?}" "${DATA:?}"
test "$(git -C "$F" rev-parse HEAD)" = c0e4b1f21f1eb214c9b0a956e886fdca0f468d61
test "$(git -C "$C" rev-parse HEAD)" = 726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63
test -z "$(git -C "$F" status --porcelain)"
test -z "$(git -C "$C" status --porcelain)"
mkdir -p "$B" "$DATA"
export CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=1 PYTHONDONTWRITEBYTECODE=1
(cd "$F" && cargo +1.100.0 build --release --locked --offline -p nazo-state --all-features --target-dir "$B/target-f" && NAZO_TEST_DIRECTORY="$DATA" cargo +1.100.0 test --release --locked --offline -p nazo-state --all-features --target-dir "$B/target-f")
(cd "$C" && cargo +1.100.0 build --release --locked --offline -p nazo-state-server --target-dir "$B/target-c" && cargo +1.100.0 test --release --locked --offline -p nazo-state-server --target-dir "$B/target-c")
bash "$G/directory.sh" "$F" "$B/target-f/release" "$DATA"
bash "$G/build-probes.sh" "$B/target-f/release" "$B"
"$B/native"
python3 "$G/run-resource.py" "$B/resource" "$DATA"
server="$B/target-c/release/nazo-state-server"
python3 "$G/wire.py" "$server" "$B/gate.so" "$DATA"
python3 "$G/expiry.py" "$server" "$DATA"
python3 "$G/peer.py" "$server" "$DATA"
t=$(find "$B/target-f/release" -type f -executable -name 'owned_many_durable-*' -print -quit)
python3 "$F/tools/acceptance/check_owned_many_faults.py" --test-binary "$t" --data-root "$DATA" --output "$B/f-faults.json"
```

从同一仓库获取下列固定 Git 对象后执行。基于 detached 源码的复核包含清单本身的差异，禁止在受测 checkout 上重新生成清单。

```bash
f_evidence=284f1bad69a230b2be27b42e7272f3d406a1f60e
c_evidence=8529bbace6ad1b7e3a16c861f1477c2ae316d866
mkdir -p "$B/archive" "$DATA/extra"
git -C "$F" archive "$f_evidence" docs/convergence/21001/receipts | tar -x -C "$B/archive"
git -C "$C" archive "$c_evidence" research/atomic-wire/performance | tar -x -C "$B/archive"
git -C "$C" show 556fae46c7b09687ffa3b601453de0dc793d1991:docs/convergence/source-manifest.json > "$B/c-corrected.json"
f_receipts="$B/archive/docs/convergence/21001/receipts"
c_performance="$B/archive/research/atomic-wire/performance"
bash "$G/run-extra.sh" "$f_receipts" "$B/target-f/release" "$DATA/extra"
python3 "$G/identify.py" "$F" "$C" "$B/c-corrected.json" "$B/target-f" "$B/target-c" "$B"
python3 "$G/reduce.py" "$f_receipts" "$c_performance"
```

程序使用退出状态判定。resource 的 renew/open 子过程预期以 3 退出，脚本验证同一文件锁的 WouldBlock 与外层 InvalidData。hold-before 等用同步点控制，负载时间、TTL 余量、内核队列字节、并发代数和本机构建路径允许随执行改变。初次并行构建失败日志保留在 f-build-test.log 和 c-build-test.log，串行全量结果见 f-serial-full.log 和 c-serial.log。
