# 现有 WAL 的区段物理成本

本轮延续 [#74](https://github.com/nazozero/nazo-state/issues/74)，继承 [088a77c1](https://github.com/nazozero/nazo-state/blob/088a77c1b7505bc45e9fddb1e18a7cb41bc1edb3/research/74-local-durability/CHECKPOINT.md)。唯一引擎基线为 af3f425c13d345e168eddb91dec60ee53baee237。四分区实现和生产文件不参与修改。研究编译为 Rust 1.100.0、Edition 2024、release、ThinLTO、一个 codegen unit、锁定依赖。

## 最短路径的边界

生产记录头为长度、长度补码和 CRC，payload 使用原来的 Postcard。自然合批只在批末做一次 fdatasync，随后原生 Store 发布，再由调用者 ACK。恢复以真实文件 EOF 作为权威边界。头或 payload 因 EOF 缺少字节时截断；已有完整尺寸的坏校验报 InvalidData，在打开失败路径保留原文件。当前 checkpoint 仍是写新 inode、同步、rename、同步目录，再停止引用旧 inode。

用 8 MiB 文件操作的 FIEMAP 直接验证该边界。两处挂载上，KEEP_SIZE 和 ZERO_RANGE|KEEP_SIZE 保留 8 B EOF，远端区段仍为 unwritten。非零填充和 fsync 后 FIEMAP 标记整段 written，将 8 MiB 截回 8 B 就只剩一页。再次预留重建的是 unwritten 范围。PUNCH_HOLE 保持 8 MiB EOF 并释放尾块，无法提供生产的尾部信号。该结论限定在实测 Linux/XFS/overlay 配置。

生产解析器实测反例：

- 两次完整的原生双键事务成功后，保留完整末帧的长度，用零替换 payload 尾部。打开返回 InvalidData。将文件切到相同末帧前缀，制造真实 EOF，打开则截断并重放之前的完整双键事务。两文件补为相同预写长度后逐字节相同。单凭预写数据和旧编码无法同时保留这两种判定。
- 覆盖一代的有效前缀、留住同一文件旧世代的合法尾帧，原解码器会重放旧尾。世代可以排除旧记录，仅确定世代仍无法区分同代的 CRC 损坏和未完成写入。要获得同样判定，需要受信边界与数据的持久关系，例如文件系统的真实 EOF、明确的原子发布接口或另有独立持久证据。其同步和读写必须计入。
- 当前挂载在 KVM 中，使用 5.4.241 内核。确切 DMA、块层顺序、真实设备掉电、硬件原子写单位均未证明。软件注入和进程 SIGKILL 只验证接口与恢复。保护受损介质时遵循上一轮 S 的信息论约束，对相同可观测镜像不能得出不同结论。 [Linux 分配接口](https://man7.org/linux/man-pages/man2/fallocate.2.html) · [FIEMAP](https://docs.kernel.org/filesystems/fiemap.html) · [ext4 原子写要求](https://docs.kernel.org/filesystems/ext4/atomic_writes.html)

## 单变量和等价性

- 真实 WAL 的 append/KEEP_SIZE 在同一 ELF 通过环境变量选择。研究 journal 的差异仅在 open/reopen 与 checkpoint 写临时 inode 前应用预留。追加循环、事务帧、合批、文件同步、内存发布、ACK、真实 EOF 和恢复器全部相同。安全预留能跨 reopen 继续使用同一 inode 的保留区域。checkpoint 结束时旧 inode 释放，新的未写范围重新预留。预留在磁盘紧张时可提前暴露 ENOSPC，实验已注入并保住旧 WAL。默认功能与生产均不更改。
- 以 256 个 live keys 开始，两段等长固定工作量夹同一位置的 checkpoint。每个配对的写入数、逻辑 WAL 长度、重开剩余历史帧数和全量原生状态逐一校验。两组分别使用 256 KiB/12 MiB 作为 64 B/4 KiB 的覆盖空间。加载参数只额外占用物理块，从不缩短逻辑历史或更换 codec，也不设工序特有批量。一个进程计入初始化、稳定窗口、同步式 checkpoint、重新打开，另报 CPU、进程 RSS/PSS、盘占用和维护停顿。重开为热缓存，因测量前独立校验全部帧。页缓存占用和块设备真实写放大不在 RSS/PSS 或 st_blocks 中。
- 四调用者按确定的键集合各自执行读写，读入已知当前版本。1/4 调用者、64 B/4 KiB、100% 写，另有 20% 和 50% 写闭环混合。读与写在同一个执行循环，回读全字节验证。负载生成在计时外，应用值创建、API 调用、同步与返回在计时内。三轮平衡配对，两宿主各 10 个格子。工具不注入逐笔时钟，也不增加主跑分的探针。
- 真实预写满无法保留该恢复合同，物理收益由单独回放测量：从原引擎捕获完整 WAL 原字节和实际 fdatasync 边界，保留每帧两次 write 和每批一次 fdatasync，同一轨迹分别落到增长文件和真正写满区段。捕获不参与引擎排名，回放无应用发布、ACK 或恢复语义。回放实际验证所有已写字节，计入初次填充。它量化可实现的物理收益，不能作为通用预写 WAL 候选的吞吐。
- 两个环境均限定八 CPU，实验按访客拓扑选不同核的 vCPU。宿主物理核和设备独占未验证。本轮仅在 #74 的 XFS md 和 overlay 上比较，各宿主的数据不可按硬件型号归并为独立物理样本。

## 复现

在研究提交的 checkout 中执行，SITE=1 是 XFS，SITE=2 是 overlay。修改 panel.py 中固定的核心和文件系统根路径可迁移。使用空的输出目录和专用研究数据路径。原始结果及数据 SHA 见 evidence。

```sh

D=/workspace/nazo-wal-reuse-repro
mkdir -p "$D"
git worktree add --detach "$D/src" <本研究提交>
P="$D/src/research/74-wal-extents"
cp "$P"/*.py "$P"/*.c "$D/"
cd "$D"
SITE=1
ROOT="$D/disk"
if [ "$SITE" = 1 ]; then
  VOLUME=$(docker volume inspect nazo-persist-causal-20261201 --format '{{.Mountpoint}}')
  ROOT="$VOLUME/nazo-wal-extents-repro"
fi
mkdir -p "$ROOT"
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 build --release --locked \
  --manifest-path "$P/Cargo.toml" --target-dir "$D/target"
for SIZE in 0 262144; do
  NAZO_WAL_RESERVE_BYTES="$SIZE" NAZO_TEST_DIRECTORY="$ROOT" \
    flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 test --release --locked \
    --manifest-path "$P/Cargo.toml" --target-dir "$D/target" --lib -- --test-threads=1
done
python3 extent.py "$ROOT" "$SITE"
python3 -u panel.py "$SITE" "$ROOT"
cc -O2 -Wall -Wextra -fPIC -shared -o probe.so probe.c -ldl
python3 -u faults.py "$SITE" "$ROOT"
python3 -u replay.py "$SITE" "$ROOT"
cc -O2 -Wall -Wextra -fPIC -shared -o rotation.so rotation.c -ldl
python3 -u rotation.py "$SITE" "$ROOT"
python3 "$P/analyze.py"
```

[逐轮表及结论](evidence/RESULTS.md) · [Checkpoint](CHECKPOINT.md)
