# 同 inode 的物理容量与逻辑提交边界

独立研究 C，延续 [#74](https://github.com/nazozero/nazo-state/issues/74)、[5ea1751e](https://github.com/nazozero/nazo-state/blob/5ea1751e3d12f8586715b9bc8f372d455ec0ca72/research/74-wal-extents/CHECKPOINT.md) 及 [088a77c1](https://github.com/nazozero/nazo-state/blob/088a77c1b7505bc45e9fddb1e18a7cb41bc1edb3/research/74-local-durability/CHECKPOINT.md)。生产基线 af3f425c13d345e168eddb91dec60ee53baee237，生产源码及前两轮研究目录无修改。结束简单文件预分配方向。

## 布局和不变量

1. 同一个 inode 前部是 4 KiB 的格式头空间及预写满的变长 payload 区。格式头存储容量、世代和 CRC。末部是可追加的记录区。事务先写原 Postcard payload，再追加原长度、补码、CRC 共 20 B 帧头，长度最高位表示 payload 位于前部。连续 payload 地址由已有长度隐式给出。超出物理容量的事务继续用原格式内联，能装入剩余容量的事务仍可分离写。研究格式独立于 NZSTATE1。
2. Committer、调用者自然合批、Store 的原生类型与所有权、事务编码、TTL、锁、发布和应答顺序继承 af3。每批原样调用同 inode 的一次 fdatasync。同步成功前完整事务可能被恢复，和 af3 的不确定失败结果一致。
3. **真实 EOF 仍是决定边界。** payload 半写未追加标头不可达，最后标头不足 20 B 可截尾。完整标头引用的 payload 不符 CRC 时起错并保留证据，即使程序未 ACK 也不静默退回。顺序地址只由完整帧定义。正常崩溃中的旧尾部凭 truncate、文件同步、原子交换和目录同步排除。已确认的 inode 长度若在事后整体回滚，仍受不可区分性限制。
4. **只回收不可达的文件。** 新世代用 standby inode。把账本截到 payload 区右端，写入新世代头和快照，同步整个文件，原子 RENAME_EXCHANGE，再同步目录。查验活动与备用不是同一 (device,inode)。重开只认活动名，先同步文件和目录再开放写入。首次轮转新建备用，往后两 inode 交换。filled 截后缀保留已写的 payload 区，旧字节不可达。sparse 对照同样交换，每次把 inactive 的 payload 区重置为未初始化空洞。
5. 读取是双顺序流。BufReader 读取账本，另一个有界 BufReader 通过 positional read 读取 payload。不扫描未用的整个保留区。两次查找和缓存的费用依然计入。checkpoint 与 af3 一样记录 live 快照，两个 inode 的占用均计入。

两个 KVM 挂载（XFS md 9:0 与 overlay 0:5560，Linux 5.4.241）均能交换 inode 和同步命名空间。截后缀的 FIEMAP 物理前缀起点不变。对齐 4 KiB 的 O_DIRECT/pwritev2 RWF_ATOMIC 返回 EOPNOTSUPP。FICLONE 可用，独立诊断确认第一次覆盖克隆的块时物理映射移到私人块，克隆本身也保持了源文件 EOF。它没有提供同时消除重新分配和 EOF 的证据。当前无物理掉电、专属物理设备或介质写入量证据。 [文件同步合同](https://man7.org/linux/man-pages/man2/fsync.2.html) · [RENAME_EXCHANGE](https://man7.org/linux/man-pages/man2/rename.2.html) · [设备原子写条件](https://docs.kernel.org/filesystems/ext4/atomic_writes.html)

## 对照口径

- 同 ELF 三臂 inline、sparse、filled。七个负载，同挂载三轮平衡顺序。三等长窗口夹两次相同 checkpoint，第二次为物理复用。固定 256 个键及每线程操作流。校验每组的操作、已写记录数、live 值及重开等量历史。所有布局用默认安全哈希。无逐笔计时的结果用于主要吞吐。
- 生命周期计入创建、初始化、256 次初始同步插入、三窗口、两次轮转和重开。RSS/PSS 每 50 ms 采样并测窗口端点。盘占用含活动、备用 inode。重开为等历史的热缓存，先额外审计。独立 ELF 长轮统计 102,400 笔四调用者 4 KiB 80/20 和 24 次 checkpoint。API 分位数只统计已进入 API 的请求，维护计入总吞吐并单列。
- 物理对照只改变账本是否已经初始化并固定 EOF。payload 位置、字节、每笔两写、每批一次同步相同。固定 EOF 臂没有引擎恢复合同。这个控制识别推进 EOF 相关的合计成本，未逐项识别文件系统日志、设备页写和远端复制。I/O 探针辅助归因，时长包含调度和内核/设备等待。
- 两站分别测试 5 种追加故障、4 种第二次轮转故障、3 种完整字节损坏，每种 split 布局各一次。Rust 定向测试校验冷事务成员、删除、TTL、原生借用；重开后直接回收而不重做业务操作；大值内联后续仍使用 pool；备用别名必须拒绝。软件短写、EIO、SIGKILL 单独报告。
- 前轮官方竞品结果保持原口径。当前仅做 af3 的因果配对，候选没有稳定综合收益，避免重复 Kevy/Redis/Valkey 排名。

## 复现

在研究提交 checkout 中执行。site 1 使用既有 XFS，site 2 使用 overlay。执行前核对专用数据目录和 CPU。

```sh
D=/workspace/nazo-boundary-repro
mkdir -p "$D"
git worktree add --detach "$D/src" <本研究提交>
P="$D/src/research/74-split-eof"
cp "$P"/*.py "$P"/*.c "$D/"
cd "$D"
SITE=1
ROOT="$D/disk"
if [ "$SITE" = 1 ]; then
  VOLUME=$(docker volume inspect nazo-persist-causal-20261201 --format '{{.Mountpoint}}')
  ROOT="$VOLUME/nazo-boundary-repro"
fi
mkdir -p "$ROOT"
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 build --locked --release \
  --manifest-path "$P/Cargo.toml" --target-dir "$D/target"
python3 qualify.py "$ROOT" "$SITE"
python3 reflink.py "$SITE" "$ROOT"
python3 panel.py "$SITE" "$ROOT"
cc -O2 -Wall -Wextra -fPIC -shared -o fault.so fault.c -ldl
python3 fault.py "$SITE" "$ROOT"
python3 physical.py "$SITE" "$ROOT"
cc -O2 -Wall -Wextra -fPIC -shared -o sysprobe.so sysprobe.c -ldl
python3 sysprobe.py "$SITE" "$ROOT"
python3 tail.py "$SITE" "$ROOT"
export NAZO_BOUNDARY_CAPACITY=65536 NAZO_TEST_DIRECTORY="$ROOT"
NAZO_BOUNDARY_LAYOUT=inline flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 test \
  --locked --release --manifest-path "$P/Cargo.toml" --target-dir "$D/target" --lib -- --test-threads=1
for arm in sparse filled; do
  NAZO_BOUNDARY_LAYOUT="$arm" flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 test \
    --locked --release --manifest-path "$P/Cargo.toml" --target-dir "$D/target" \
    --lib -- pool_tests --ignored --test-threads=1
done
python3 "$P/analyze.py"
```

[结果](evidence/RESULTS.md) · [Checkpoint](CHECKPOINT.md)
