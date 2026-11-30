# P9 → F：交付最小可复核候选，默认不采用

## 接收结论

**F 保持现有生产实现。本轮没有通过通用采用门的准入改动。**
新候选能解除一个可控的跨分片读阻塞区间，但普通 mixed50 尾部、全分片 CPU/写 P99
和与既有 P8 强控制的比较都给出反证。交付是完整路径验证过的研究候选、确定性进展见证
和全部正常/不利观察，不是默认合并建议。[完整报告](REPORT.zh_CN.md)
与[全部绝对值及配对范围](results/processed/TABLES.md)是采用判断的依据。

## 唯一生产补丁及精确基线

- 接收基线：F8 `cb6b816923bd6f074599e7eda7afed3dea2df7d5`。
- 被测源：`ac4e5e838676e87426e218af969b6d25886b5979`，Draft [PR #59](https://github.com/nazozero/nazo-state/pull/59)。
- [prefix-admission.patch](adoption/prefix-admission.patch)：仅 `src/store.rs`，**30+/2−**，包括文档。
- Patch SHA-256：`7b62008d3f96ecd4a5bffd51823958932c2a35b61ec7cb21a871913b93595572`。
- 已在独立目录从 F8 原文件实际 `git apply --check`、应用，并逐字节确认结果等于
  被测 `src/store.rs`；其余生产源码和 Cargo 输入等于 F8。
  [接收绑定](adoption/RECEIVER_BINDING.json)记录精确 hash。

F8 已包含 P7 拒绝候选锁外同步 Drop、第一次定位复用、原子 TTL 摘要及 F8 退休数组复用，
不重复交付这些工作。此 patch 也没有叠加 P8 逆序释放。

候选只在事务取得第一个 shard 后，对后续 shard 尝试 `try_write`。第一次失败时，
清空尚未观察状态的已有 guard 前缀；不持其他锁地等待该 shard，随即释放，再沿原排序
完成一次 F8 阻塞获取。复用已有 Vec 容量，无新增锁、共享字段、退休队列或重试循环。
**后续 F8 fallback 仍可能持前缀等待；并非任意时刻都消除了前缀阻塞，也不保证无饥饿。**

`try_write` 在当前 parking_lot 0.13.0 的 PARKED-only 状态也可能失败，因此“失败”不等于
必有正在执行的冲突 callback。成功路径仍先获得完整锁集，随后才定位/观察 TTL、运行
一次 callback、before-publication、发布、解锁和同步退休。原顺序释放、错误及 panic RAII
边界保留。不能提前释放 callback 的 Keep 依赖，因为它可能决定其他键的写入。

## 完整路径的采用反证

以下为新候选/F8 的**直接逐重复比值中位数**。吞吐大于 1 更好；CPU 和尾部小于 1 更好。
完整三重复范围、绝对值与所有负向轮次另列，不通过中位数乘积构造比较。

| 条件 | 吞吐 | CPU/op | 读 P99.9 | 写 P99 | 写 P99.9 |
|---|---:|---:|---:|---:|---:|
| 普通 bytes mixed50，1 worker | 0.9618 | 1.040 | 1.194 | 1.050 | 1.414 |
| 普通 bytes mixed20，8 workers | 0.9155 | 0.5950 | 0.6154 | 0.7891 | 0.7827 |
| Vec64 双键热点写＋普通读 | 17.77 | 0.1103 | 0.02382 | 0.2359 | 0.06078 |
| Vec64 不同键共享同一对分片 | 7.607 | 0.2220 | 0.01649 | 0.1542 | 0.04752 |
| Vec64 完全分离分片 | 0.9823 | 1.024 | 1.005 | 0.8621 | 1.023 |
| Scalar 全 256 分片写＋普通读 | 1.070 | 1.139 | 0.5236 | 1.131 | 0.7533 |

普通单线程 mixed50 的读、写 P99.9 各 **3/3 更差**；全 256 的 CPU/op 和写 P99 各
**3/3 更差**。普通 mixed20 的吞吐范围为 **0.7534–2.015×**，纯读为
**0.4741–2.171×**：没有稳定普通负载收益证据。严格 CPU sanity gate 通过只说明原始
算术与预声明窗口约束自洽，不证明物理环境平稳，也不能将这些变化全部归为噪声。

P8 逆序释放在本轮已补齐 **F8 接收端同 ELF 性能控制**，并且比新候选更强：
新候选/逆序的热点普通读双键场景吞吐 **0.2635×**、CPU/op **2.136×**；全 256 场景
吞吐 **0.5074×**、CPU/op **2.106×**。逆序本身也有普通纯读和 disjoint 的吞吐/CPU
反证，不因此晋级默认。不添加自动策略来掩盖这些取舍。

## 正确性、生命周期与机制证据

- 完整 all-features debug：**58 ordinary + 2 doctests**；fmt、strict Clippy 通过。
  子进程入口和可选 Linux 见证的 ignored 状态保留，不计为通过。
- 新 native partial-overlap/all-state 测试：4 个循环重叠 writer，**2,048 次写 callback、
  4,100 个非 Clone owner**；每次 transaction 返回后立即断言旧值已恰好析构一次，最终 owning remove
  保留真实 payload 地址，所有 owner 最终恰好析构一次。返回前同步完成由实际源码 Drop
  顺序与这些断言共同支持，单独的返回后断言不排除一个足够快的异步实现。
- Release 新测试 **2/2**。Linux 见证先看到事务线程睡在 kernel futex，才探测较早
  shard 普通读取；候选读进展通过，F8 与逆序控制都只在预期读进展断言失败，native
  生命周期控制通过。不是靠一个 sleep 推断事务已持锁。
- 16 个独立分段诊断、5,760,000 次调用：热点/共享分片对少了 voluntary switches，
  全 256 反而两次都增加 switches 和 worker CPU，慢普通 read 仍主要在 callback 前。
  pre 包含 hash/准入/lookup，不全等于锁等待；诊断不替代正常性能。
- 四次软件 CPU profile 没有任何栈样本；成功退出不构成有效热点剖析。完整空结果保留。
- 原生成功调用的退休仍在返回前同步完成；Durable 保留真实 sync-before-publication。
  [正常/持久化结果](results/processed/SUMMARY.md)与[独立数值审查](audit/FINAL_NUMERIC_REVIEW.md)
  分别列出完整调用、CPU 资格和 P99.9 样本门。

实际 ELF 审查排除了全 256 新增 2 KiB order 复制的猜测；双键 Vec64 的栈帧实增
32 B。普通 bytes 完整 worker 归一化后相同，新增事务 helper 不在其执行路径。
这些机器码事实不能量化为某个尾部的唯一原因；不同地址/对齐、运行时调度及物理资源
仍未隔离。见[正式 ELF 审查](audit/FORMAL_ELF_REVIEW.md)。

## 与 F / U 后续工作的边界

最终只读刷新记录于 [LATEST_F_U_REFRESH.md](audit/LATEST_F_U_REFRESH.md)。
U9 PR #58 的 checkpoint owning-bytes→journal ownership→释放 shard→I/O 顺序与本
候选位于不同阶段，不能把 U 的结果算成本候选结果；两者组合没有新的构建/测量验收。
普通 U mixed20 没有 transaction/checkpoint，其历史尾部原因仍未由本轮解决。

仅按这两个 hunks 审议，避免覆盖 F 新读路径或 U/S 的 Durable/WAL 代码。若 F 接收端
已改变，先做源码冲突/合同核对，不能凭 F8 的 source/ELF 成绩自动给新组合资格。
本轮默认决策已结束：**不合并，不重跑旧矩阵挑更好值；保留进展见证和负结果。**
