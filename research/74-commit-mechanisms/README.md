# 可信提交机制筛选

独立研究 C，延续 [#74](https://github.com/nazozero/nazo-state/issues/74)。生产参照 [af3f425](https://github.com/nazozero/nazo-state/commit/af3f425c13d345e168eddb91dec60ee53baee237)。继承 [8d63e993](https://github.com/nazozero/nazo-state/issues/74#issuecomment-7307419727)、[5ea1751e](https://github.com/nazozero/nazo-state/issues/74#issuecomment-7307046756)、[088a77c1](https://github.com/nazozero/nazo-state/issues/74#issuecomment-7306783038)、[S 27456852](https://github.com/nazozero/nazo-state/tree/2745685298ebce00e90b4bdb319f3b5f326d7eb9/research/49-delta-reuse) 与 [S 22ae4b0e](https://github.com/nazozero/nazo-state/tree/22ae4b0ef3a8f327e535082b48f8435775c81d46/research/49-addressed-decisions)。本轮只筛选机制，保留生产基线。

## 必要证据和范围

- 写入原子性防止观察到半个写入或并发穿插，其范围由接口说明。持久化原子性还要求电源故障后只有完整旧或完整新结果。一条同步调用可以批量封存多笔决定，但每笔需要可独立解释的有效边界和正确的依赖顺序。系统调用数量、持久依赖数量和设备真正执行的 flush 次数三者分别记账。
- 完整性检查验证可见记录的结构和内容。新鲜性要求知道应该存在哪个有效决定。合法旧版本、完整 ACK 尾见证消失、读过新 A 的 C 幸存，均可能与另一段合法历史同像。同一故障若能一起移除决定和见证，CRC、地址绑定及多存一份同域指针都不能补回信息。需要在所声明的失效后仍能观测的可信证据。S 的地址绑定适用于完整错置与一位翻转，已有两位错置反例。
- EOF、正式文件名、根指针、可用的硬件全范围原子写都可承担发布。已初始化内存或物理容量本身不给有效长度。前轮的短 EOF/完整坏 CRC 同像及旧世代合法尾重放继续构成接受条件。
- S 的变更帧去掉了冷值复制，64 B 应用写入可封存 32 B 更新，并用局部世代而非全局提交序。但安全截尾要求重验世代、键锁以及同名 inode。任意线程或布局都可能留下长期活记录挡在回收边界后。S 的通用有界回收仍未证明。这里仅在固定、不交叠的通道归属中测试局部自然批、保存每个键的最新值和等历史重开。跨通道依赖或任意多键事务的代价不从这些结果扣除。

## 成熟实现源码筛选

| 机制 | 这一层真正承担的决定 | 仍需收费的工作 |
| --- | --- | --- |
| af3f425 Committer | 现有文件的完整独立校验帧和 EOF。调用者领队取现就绪队列，一次 fdatasync，随后发布和 ACK | 单写者同步窗口，增长式 inode，历史恢复，checkpoint |
| 官方 Kevy Embedded 7.0.0 | 分片 AOF 强同步路径，事务结束标记写在同一待封存组。group 接口先刷和同步再返回 | 分片打开和 AOF 重写成本。不能从独立分片推断跨分片整笔发布 |
| SQLite WAL FULL | 同一个数据库内的有效提交帧和 WAL 同步 | 两个独立 WAL 没有共同决定。应用把 ATTACH 当作跨库事务会失去跨库崩溃原子性 |
| SQLite 回滚日志 | 每个库的旧像和 super-journal 支持多库原子提交 | 一个共享决定，先确保数据与回滚依赖，涉及多次写入、同步和命名空间操作 |
| LMDB 默认强同步 | 刷写 COW 数据，再更新轮换 meta 页。重开使用合法根 | 单写者、旧页与读者引用、分配和 meta 发布。不能将弱同步开关当强对照 |
| SQLite F2FS 原子批 | 只有文件系统宣告批原子能力才走 BEGIN/COMMIT_ATOMIC_WRITE，底层为 F2FS 专用 ioctl | 需确认构建选项、真实文件系统及掉电合同。当前两台没有相应挂载和可用块层资格 |

[Kevy 事务源码](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/aof_txn.rs) · [Kevy 重写](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store_persist.rs) · [SQLite WAL](https://www.sqlite.org/wal.html) · [SQLite 原子提交及 super-journal](https://www.sqlite.org/atomiccommit.html) · [SQLite F2FS VFS](https://github.com/sqlite/sqlite/blob/version-3.54.1/src/os_unix.c) · [LMDB 同步与 meta 源码](https://github.com/LMDB/lmdb/blob/ba47717cc87753f86f24135c17bfaaa82d5daf53/libraries/liblmdb/mdb.c)

## 本轮机制

复用基线调用者领队和恢复程序，只更换字节写出的系统调用。同一 ELF 比较 plain（按帧写头和正文再同步）、vector（pwritev2 聚集同一组头和正文，随后 fdatasync）与 dsync（相同向量开启 RWF_DSYNC）。两向量臂在成功写满批次才会确认。实际短返回、错误、退出不应答，关闭出错通道，重开保留完整未应答前缀或拒绝坏完整帧。实验是至多八调用者，向量上限八帧，任何更大队列或生产短写重试策略未通过资格。RWF_DSYNC 不提供通用掉电原子写。它合并系统调用，仍需相应的同步和文件长度维护。 [pwritev2](https://man7.org/linux/man-pages/man2/readv.2.html) · [Linux v5.4 XFS 同步路径](https://github.com/torvalds/linux/blob/v5.4/fs/xfs/xfs_file.c)

四调用者、1/2/4 条通道，两个固定窗口夹一次全库工作量相同的已知四键快照，分别回收每条不交叠的历史。每臂三轮，同宿主同 ELF。初开、正式窗口、回收、热重开、进程 CPU、每约 50ms RSS/PSS、盘 st_blocks 与 P99 都固定。盘字节是逻辑已分配空间，不是 NAND 写入量。短窗口尾部只报告到 P99。额外八调用者子面板只证明天然就绪成批和同时同步，探针扰动不进入四调用者排名。八调用者在相同的八 vCPU 配额跑，包含同核 SMT 对。峰值同时同步是系统调用时间重叠，不等于设备底层能独立 flush。

真实引擎参考只跑同一条四调用者、4 个独立键、4 KiB 应答严格的公开 API 写入。Kevy 使用 crate 7.0.0，AppendFsync::Always，256 分片，默认安全哈希，禁用自动重写。af3 同源生产库。两组都在相同位置做公开 checkpoint/rewrite。raw 层没有引擎的通用路由、跨键协调、动态回收或 TTL；吞吐不可当作引擎综合排名。

Redis 与 Valkey 属网络服务，另保留此前官方同主机 TCP 的同步 AOF 对照。旧样本的 256 键、10 万笔、4 KiB 在 XFS 上 Redis 8.12.0 1,305 op/s，Valkey 9.2.1 1,157 op/s，P99.9 22.823 / 24.986 ms，CPU 和内存包含客户端及服务器。它们与上面的四键实验使用不同历史长度，不产生新的对比倍数。 [此前网络部署对照](https://github.com/nazozero/nazo-state/blob/088a77c1b7505bc45e9fddb1e18a7cb41bc1edb3/research/74-local-durability/evidence/RESULTS.md)

## 环境资格

Linux 5.4.241，两处 KVM 容器。XFS md0 9:0 报告 write back，20 条 VirtIO 子设备，样本 vdb 报告 write through、FUA=0。overlay 0:5560 无目标物理映射证明。两台没有 CAP_SYS_ADMIN，未暴露 /dev/kvm、loop-control、dm 控制和 fuse，未列出 F2FS。没有重复试探前轮已被拒绝的 4 KiB RWF_ATOMIC。Windows D: 是 512 B 逻辑、4096 B 物理扇区的 NVMe，扇区详细资格查询拒绝访问，当前也无可隔离介质的掉电控制。操作系统读数无法证明宿主缓存和断电故障域。

下一阶段若使用原子设备机制，最低资格是可隔离的目标设备及命名空间、可验证原子范围/对齐/段数和真实 API 组合、明确的缓存与掉电防护及写入排序合同。有宿主块轨迹用于区分排队、缓存和 flush，先在牺牲卷做写入边界枚举及实际断电恢复。用外部 ACK oracle 固定短写、完整腐败、旧世代、全尾丢失、依赖幸存、恢复后再掉电。原子写范围外必须保留原有等价流程。F2FS/ioc 或其他 VFS 声称批次原子也要独立核验。设备资格或新机制证据缺失时，保留现有基线。

## 复现

独立 checkout。Rust 1.100.0，Edition 2024，release ThinLTO、codegen-units=1、锁定依赖。site 1 用 XFS 的专用子目录，site 2 用 overlay。核对 CPU 与目录，数据脚本需要空输出目录。

```sh
D=/workspace/nazo-mechanisms-repro
mkdir -p "$D"
git worktree add --detach "$D/src" <本研究提交>
P="$D/src/research/74-commit-mechanisms"
cp "$P"/*.py "$P"/*.c "$D/"
cd "$D"
SITE=1
ROOT="$D/disk"
if [ "$SITE" = 1 ]; then
  VOLUME=$(docker volume inspect nazo-persist-causal-20261201 --format '{{.Mountpoint}}')
  ROOT="$VOLUME/nazo-mechanisms-repro"
fi
mkdir -p "$ROOT"
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 build --locked --release \
  --manifest-path "$P/Cargo.toml" --target-dir "$D/target"
NAZO_MECHANISM=plain NAZO_TEST_DIRECTORY="$ROOT" \
  flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 test --locked --release \
  --manifest-path "$P/Cargo.toml" --target-dir "$D/target" -- --test-threads=1
cc -O2 -Wall -Wextra -shared -fPIC -o probe.so probe.c -ldl
cc -O2 -Wall -Wextra -shared -fPIC -o sqlite_fault.so sqlite_fault.c -ldl
python3 run.py "$SITE" "$ROOT"
python3 faults.py "$SITE" "$ROOT"
python3 probes.py "$SITE" "$ROOT"
python3 coexist.py "$SITE" "$ROOT"
python3 sqlite_probe.py "$SITE" "$ROOT"
python3 "$P/analyze.py"
```

[结果](evidence/RESULTS.md) · [Checkpoint](CHECKPOINT.md)
