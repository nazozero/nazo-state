# F4 三机基准收据

`rounds.zip` 保存最终计分的 2,688 个新进程的原始 JSONL。三列主机使用同一组输入种子，程序运行顺序按主机、种子和计时档轮换。每个持久化进程在退出前核对全部现存值，并由子进程重开验证。F4/F3 归档另起子进程在新工作目录恢复。Memory 只验证内存结果。来自被后续源码替换的预跑未计入。

| 数据 | 计分进程 | 每格每臂吞吐/延迟配对数 | 调用及终点 |
|---|---:|---:|---|
| memory | 576 | 6 | 冻结生产 Memory 与官方 Kevy Memory，单/四调用者、64 B/4 KiB、256/4096 键，纯读、纯写、80% 读 |
| local | 576 | 6 | #105 内存准入、逐笔目标分片 drain、Kevy AOF No，全部在终点同步 |
| f4local | 270 | 9 | F4 sealed 研究引擎重复其中五格，三臂均有终点同步 |
| production | 192 | 12 | 生产 WriteStore 的公开 insert 对 Kevy 的公开 set，各 16,384 笔且各做一次窗口末持久屏障 |
| archive | 750 | 15 | 串行 F4 full/reuse、F3 全复制、#102 Epoch、Kevy 原生 snapshot，共五格 |
| parallel / parallel_extra | 162 + 162 | 9 | 四路 F4 reuse、串行 F4 reuse 和 Kevy 原生 snapshot，每批三格 |

`paired.csv` 给出候选和对照的绝对中位数、逐对比值中位数、范围与方向计数。`n` 是两臂都有该项观测的配对数。较大值对吞吐有利，对耗时、CPU 和写入量通常不利。绝对列使用各臂全部可用样本，尾部比值只使用双方都达样本门槛的交集。完整指标、全部臂两两比较以及分主机汇总可由原始数据重新生成。

## 复核存档数据

在本目录运行，输出目录须为新目录。只复核存档时，Python 3.10+ 即可。

```sh
sha256sum -c SHA256SUMS
python3 replay.py /tmp/f4-replayed
```

输出包含每轮完成量、绝对 ops/s、CPU、RSS/PSS、写入量、重开/恢复及分位数。Memory 原始计量采用 ns/op 和 ns；其余阶段采用 µs/op 和 µs，均以 CSV 的指标名为准。三个环境的实读内核、CPU、配额和文件系统值在 `identities/`。每条持久化计分行记录 ELF SHA 与 CPU 掩码。Memory 的双引擎共用同一 ELF，原始 runner 在执行前核验固定 SHA。

## 从冻结源码重跑

需要 x86-64 Linux、Rust/Cargo 1.100.0、Python 3.10+、完整的 nazo-state Git 历史（含下面两次提交）、可用的锁定依赖。每台计分机至少提供四个独立核心及五个可用逻辑 CPU。异设备导出控制使用能容纳约 6 MiB 的独立 /dev/shm。构建可只进行一次。

```sh
sh rebuild.sh /path/to/nazo-state /tmp/f4-build
```

将新建的 `/tmp/f4-build/run/` 复制到三台隔离的 Linux 机器，依次给每台指定唯一的顺序标签。标签仅决定交错顺序。每台使用空的结果目录，runner 会拒绝覆盖同名数据。

```sh
sh /path/to/run/run-host.sh 0js
# 在另两台分别使用 78t、bad
```

收回三台各自的 JSONL 放入 `/tmp/f4-hosts/{0js,78t,bad}/`，然后运行 `python3 replay.py /tmp/f4-rerun-tables --hosts /tmp/f4-hosts`。新构建的 ELFs 可能因绝对调试路径而拥有不同 SHA，脚本将这一批的身份写入 `run/rebuilt.sha256`。发布记录中的实际 SHA 见 `identities/build.json`。

构建使用基线 `a71b8e24aa00e77483b4b4c892ed1c61488ed436` 的生产库与 F3 研究库，#102 对照使用 `b0aa63dedec3a0f771068409bdd62b66abe948e0`。Memory 原构建提交 `f02191bd7e0bc0395b4c1701b1fb4c6f7b8408c0` 与基线提交的生产 src、Cargo.toml 和 Cargo.lock 一致。F4 研究构建的 serial 完整源码及 parallel 唯一不同的 checkpoint.rs 在 `sources/f4-sources.zip`，逐文件 SHA 在 `identities/*source.json`。两种 F4 源码共享 sealed layout 与 NZWCUT03。Kevy 使用 Cargo.lock 中 crates.io 的 kevy-embedded 7.0.0，启用 core、persist，禁用自动 AOF rewrite，TTL 回收手动。

## 计时与合同

- 持久化组采用 8 个分片和互不重叠的写者键集合。每轮业务完成一半后释放保存线程与后半程业务并发。吞吐用无逐笔计时的独立进程计算，分母包含窗口末最后一次保存/屏障。初始化、首个预填保存及重开恢复各自计量。CPU 统计整个进程的用户与内核时间。
- 固定种子、调用者数、业务操作数、键/值、分片数、保存次数与缓存策略按格配对。单调用者 256 键的标签 onehot 表示小工作集，并非单个热键。sparse4k 的 256 次业务分散在 4096 个键中，共穿插八次保存。持久化统计中的 all 是全窗口业务调用，overlap 只统计与保存区间相交的调用。两类 P99.9 均要求该进程至少 10,000 个相应样本。
- 生产 WriteStore 每笔公开 insert 返回时记录已交给 OS，窗口末调用 written_prefix().sync()。Kevy AOF No 用默认共享映射暂存，普通 set 返回，无逐笔显式同步；终点 fsync_aof() 刷出先前写入。F4/f3 的内存准入、逐笔 drain_shard 与生产 WriteStore 是三种不同入口。逐笔 drain 的研究对照会承担后台往返。
- F4 保存经过验证的全局 cut 和独立归档，同时保留可重开的 live 数据。FullCopy 和 ReuseSnapshot 均验证前代快照，后者可在同设备使用硬链接，WAL 仍复制。F3 对照为既有的全局归档格式。#102 Epoch 的普通写只做内存更新，save 发布全局镜像。Kevy save_snapshot 在启用 AOF 时逐分片发布 RDB 并重写 AOF，根据快照之后的写入建立新日志基准，原生保存路径没有整库原子 cut。跨引擎归档表比较同一业务工作量与各自原生保存的成本。
- 进程 I/O 的 write_bytes 表示内核记账写入，rchar 包含缓存读取、控制及元数据读取。归档统计同时记录逻辑字节、去重 inode 的分配字节、硬链接名计数。最初的预填保存亦单独记录。真实物理轮换以业务窗口内分片 manifest 的代数增量计数。三环境均为 overlayfs；测量没有模拟断电。
- `rounds.zip` 另含三机各两种模式的五点异设备导出（30 点）、10 条本地 SIGKILL 进程恢复观测及独立 syscall trace。导出把所有文件按 SHA 读回核验，相同快照只在目标设备内复用。删除源 live 和 archive 后，从每一点恢复并检查 256 个值、1 个缺失键和新增持久写。源目录删除的 reclaim_ns 是操作耗时。
- 需要重做进程强杀和 syscall 控制时运行以下命令。它们不参与计分。

```sh
python3 fixtures/check_ack.py /tmp/f4-build/run
sh fixtures/trace.sh /tmp/f4-build/run /tmp/f4-diagnostics
```
