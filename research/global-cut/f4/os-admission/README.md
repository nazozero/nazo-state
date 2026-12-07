# 单片 OS 可恢复写确认，本地工程对照

**在 API 返回前等待操作系统接收单键更新，现有 `WriteStore` 就能消除后台线程往返。** 四写者、64 B、写满负载下，原生单库的最终屏障内吞吐为 380,894 ops/s，逐写异步排空为 117,421。单库原生值更适合作为现成实现的起点。复用 Kevy 文件映射获得了更快的小值前台路径，也发生了已确认记录损坏后第二次重开静默丢值的反例。本实验没有交付新的生产持久后端。

## 绝对成绩

单位为 ops/s，含最后一次屏障，逐臂三轮中位数。混合格计读写总操作。原生单库使用 8 个内存分片和 1 个日志，其余各臂使用 8 个独立持久分片，最终都在写线程停止后确认此前全部写入，物理同步文件数不同。

| 写者/值/读比例 | 每笔 drain | 单 WriteStore | 8 × WriteStore | 同表 AOF tick | 同表 AOF stage | Kevy embedded |
|---|---:|---:|---:|---:|---:|---:|
| 1 / 64 B / 0% | 35,699 | 961,042 | 449,646 | 572,588 | 640,613 | 653,024 |
| 4 / 64 B / 0% | 117,421 | 380,894 | 584,770 | 630,511 | 682,516 | 714,470 |
| 4 / 4096 B / 0% | 53,460 | 76,232 | 95,457 | 153,766 | 158,298 | 105,001 |
| 4 / 64 B / 80% | 371,783 | 1,420,508 | 668,752 | 778,164 | 737,674 | 762,261 |

单机为 WSL2 Linux、Docker 独立 ext4 卷、i7-14700F。每格 32,768 操作，256 个预填键，各线程写互不重叠的键，每次生成实际新内容。先确认种子，再测操作与最终屏障，进程内检验值，关闭并在另一进程重开检验全部键。每个重复内用固定种子打乱臂序。未计入计时的工作包括种子、正常重开和结果核验。单机三重复未估计置信区间。冻结 ELF、逐轮和配对比值见 [环境](final/environment.txt)、[原始数据](final/rounds.jsonl)、[中位数](final/medians.csv)、[配对](final/pairs.csv)。

### 哪部分收益来自 staging

两条受控 AOF 路径共享同一套 `MemoryShard`、互斥锁、路由、AOF 编码及载荷。直接路径调用 `Aof::append` 和 `tick` 将用户态缓冲刷新到 OS。stage 路径调用 `open_stage` 后直接 `append`。两者都在 OS 接收以后更新内存表，最后每片调用 `sync_now`。两条路径改变的机制限于文件映射与逐笔系统写。与 F3 drain 的差值还包含表交接、记录格式以及 worker 调度等成本。

四写者 64 B 的最终配对增益为 stage/direct 1.083×，屏障前为 1.894×，stage/Kevy 最终为 0.937×。该窗口 stage 执行 8 次系统 write，direct 执行 32,768 次，内核记账写入分别为 6.67 / 3.35 MiB。调用者驱动的 8 个原生 WriteStore 相对 drain 的最终配对增益为 4.98×。8 个独立库需 8 次同步，也只支持本实验的单键边界。

四写者 4 KiB 的屏障前 stage/direct 为 617,674 / 765,117 ops/s，操作 P99.9 为 1,247 / 82 µs，内核记账 160.37 / 129.40 MiB。stage 满环后会把旧数据复制到 AOF。最终屏障的文件系统波动足以改变这一格的排名。先前五臂试跑的最终 stage/direct 是 124,571 / 158,609，六臂复跑是 158,298 / 153,766。保留 [试跑原始数据](results/rounds.jsonl)。判断这一格应同时看前台尾延迟、写回和屏障成本。

### 源码与此前实验

Kevy 7 将卷上 stage 文件以 MAP_SHARED 映射。它先填完整 AOF 帧，再用 Release store 发布已提交偏移。满环、维护或显式屏障将已发布区段拷入 AOF；大记录可旁路并刷新。恢复对照 AOF 身份、长度、已排空偏移和帧校验。普通返回保证宿主 OS 仍运行时的进程退出恢复，最终 `sync_now` 才要求同步。对应版本的源码见 [文件映射](https://docs.rs/crate/kevy-sys/7.0.0/source/src/map.rs)、[环及偏移](https://docs.rs/crate/kevy-persist/7.0.0/source/src/stage_ring.rs)、[恢复和排空](https://docs.rs/crate/kevy-persist/7.0.0/source/src/aof_stage.rs)、[AOF 写入](https://docs.rs/crate/kevy-persist/7.0.0/source/src/aof.rs)。

#74 比较强同步 ACK 下的影子覆盖、预写满页、mmap 与 Direct I/O。本实验复用已发布的文件映射组件，并让两条单键路径都兑现 OS 级 ACK。#91 的原生 WriteStore 已有调用者驱动的 group commit 和写入后发布能力。本实验直接调用公开接口，不改变两份日志的 EOF 规则。参见 [#74](https://github.com/nazozero/nazo-state/issues/74)、[#91 研究记录](https://github.com/nazozero/nazo-state/blob/a71b8e24aa00e77483b4b4c892ed1c61488ed436/research/write-contract/README.md)。

## 故障与可采用范围

- 12 种臂/载荷组合各执行 8,192 次覆盖，在最后一笔 OS ACK 返回后直接 SIGKILL，无最终屏障。新进程验证 256 个键全部为最新值，并验证此前已经删除且经过种子屏障的键仍不存在。[强杀结果](final/kill.jsonl)
- 两条受控 AOF 路径均验证重复打开被拒绝，并注入前台 AOF `write` 在写入前返回 EIO。stage 用超出 4 MiB 环容量的 5 MiB 单记录触发旁路。失败后，同分片新写、屏障和读回调均被拒绝；关闭后重开恢复此前已确认的值。本控制未覆盖部分写入后的 EIO。[EIO 结果](final/eio.txt)
- 在 stage 完成 8,192 次覆盖并被 SIGKILL 后，破坏尚未排空记录的一个 CRC 字节。首次重开返回 InvalidData。公开的 `open_stage` 在返回 `torn` 状态前已经重建环，第二次重开成功，最新值校验失败。因此该组装不能作为具有拒绝损坏和保全证据合同的持久实现。[实测反例](final/stage-damage.txt)
- 这两条 AOF 控制只有独占目录、单键写读删除、排空、关闭和重开。缺失的已选文件会被拒绝；首次初始化中断的非空目录也会被拒绝。它们没有 F4 的可信见证、全库切点或历史回收。长时间增长、物理断电、磁盘满和任意提交窗口仍需独立工程证明。32 MiB 逻辑映射容量（8 × 4 MiB）与实际配置有关。

## 复现

在包含固定提交 `a71b8e24aa00e77483b4b4c892ed1c61488ed436` 的仓库中，使用 Linux、Rust 1.100、Git、C 编译器、Python 3.10+ 和独立 ext4 工作目录运行：

```sh
sh reproduce.sh /absolute/new-results /absolute/existing-scratch
```

该入口从固定提交提取依赖，在临时树编译锁定版本，运行 72 个吞吐格、12 个强杀、配对归约和两类错误控制。可用 Cargo 的正常 registry 或配置已有的锁定版 vendor。最终测试二进制 SHA-256 为 `2b22929ea1e6174ec08d83b90c19691461aee73558bbfe90e51865c6ca016e71`。文件系统路径、工具链和构建环境会影响重建 ELF 身份。
