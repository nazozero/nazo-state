# 给 F：两个正常出口的最小解锁顺序候选

**交付决定：保留完整 Baseline 为通用默认；交付有完整热点事务证据的 6+/1− 候选。**
四种热点条件的吞吐、CPU/op 与所有可用读写 P99/P99.9 在三轮中方向一致；
disjoint 尾延迟有明确反例，所以不建议直接晋级通用默认，也不增加自动选择模式。
本轮没有替换锁、引入参与者或新退休机制。

## 接收端与唯一需要的生产 patch

接收端固定为 F8 [`cb6b816923bd6f074599e7eda7afed3dea2df7d5`](https://github.com/nazozero/nazo-state/commit/cb6b816923bd6f074599e7eda7afed3dea2df7d5)。
它已经含退休复用，使用 `retired_records.capacity() == 0`。请使用
[f8-normal-reverse-release.patch](candidates/f8-normal-reverse-release.patch)，
不重复应用相对 F7 的退休改动。

| 身份 | SHA-256 |
|---|---|
| F8 原 `src/store.rs` | `7ecb5f31a1a41a1d499376f44565f7d2b3cb8e3f1e8e39b1e11be01259f00aae` |
| F8 专用 patch | `b431dde9641ff46c6c1339f9dd7a31198d115797cdd1f9d0ec4d48fbefa11945` |
| 应用后 `src/store.rs` | `14feab68b899a60bfd8957aabb74bf7449ba0f9cc700644035849028212b8a93` |

在独立 F8 快照中，补丁已通过正向应用和反向字节恢复。供接收时核对的操作是：

```bash
git apply --check /path/to/f8-normal-reverse-release.patch
git apply /path/to/f8-normal-reverse-release.patch
```

它只在 all-Keep 正常返回前、成功发布后，将现有 `locked` 依反序消费：

```rust
for (_, guard) in locked.into_iter().rev() {
    drop(guard);
}
```

按原次序获取同一完整锁集；全部修改发布后才释放；所有 guard 及其容器先释放，
再同步析构旧值。若后继必须先取较小分区，较小分区最后释放就删除了“已取得较小
分区，却仍被同一前驱的较大分区阻塞”的窗口。它不消除来自其他点写者或任意部分
重叠事务的等待。这是既有释放次序候选的完整路径验证，不是原创算法声明。

## 正常测量支持的范围

F7、C1 退休复用、C2 退休复用加逆序释放置于同一冻结正常 ELF。
8 条件 × 3 版本 × 3 重复 × 吞吐/延迟两个 passes，**144 个进程、1.8 亿次完整调用**，
均成功且经独立数值审计。吞吐 pass 无逐操作计时；P99/P99.9 来自独立 latency pass
的精确纳秒直方图。只读事务仍获取事务的写 guard。

下表是 C2/C1 的**直接逐轮比值中位数**；吞吐另列三轮范围。CPU 和尾延迟越小越好。

| 条件，均为 8 workers | 吞吐倍率 [min, max] | CPU/op 倍率 | 写 P99 倍率 | 写 P99.9 倍率 |
|---|---:|---:|---:|---:|
| scalar 同键热点、纯写 | 29.62 [28.18, 30.31] | 0.1273 | 0.07001 | 0.1197 |
| Vec64 同键热点、50% 读 | 22.58 [20.35, 23.21] | 0.1691 | 0.08020 | 0.1100 |
| Vec64 同一对不同分区、不同键、50% 读 | 15.91 [15.82, 15.99] | 0.2438 | 0.1102 | 0.1365 |
| inline4096 同键热点、50% 读 | 6.467 [6.188, 6.787] | 0.4383 | 0.2049 | 0.2428 |

与 F7 的直接吞吐中位倍率分别为 27.80、22.75、14.37、6.535。
它们没有由其他中位倍率相乘得到，也不是 F8 ELF 的测量。
[全部 8 条件、24 组比较、绝对值及全部负向](results/processed-c2/SUMMARY.md) ·
[逐轮原值](results/processed-c2/summary.json) ·
[独立审计](results/processed-c2/INDEPENDENT_AUDIT.json)

必须同时接收以下反例：

- Vec64 disjoint 的读写 P99、P99.9 全部各 3/3 比 C1 差；四项中位倍率依次为
  1.072、1.123、1.090、1.188。
- inline4096 disjoint 的写 P99.9 各 3/3 比 C1 差，中位 1.263；读 P99.9
  2/3 更差，中位 2.051；一轮吞吐 0.7147、CPU/op 1.100。相对 F7 的读 P99
  与 P99.9 也是各 3/3 更差。
- uniform 和 transaction-churn 的读写 P99 各有一轮变差，后者 CPU/op 也有一轮变差。
  短 disjoint 批次有很大的 worker 完成跨度，不能将其中位吞吐倍率承诺为稳定收益。

固定相邻分区对不能替代任意部分重叠事务；闭环 service time 不能替代开放到达
SLO；公共 advisory flock 也不是物理主机独占。三轮范围是描述性范围。

## 正确性与接收端 gate 已完成

精确 Rust **1.100.0 / Edition 2024**。隔离 F8 快照应用上述 patch，保留全部 F8
测试，另以 `tests/p8_round8_retirement.rs` 添加四项 P8 原生测试。已完成并记录：

- fmt 与 strict Clippy。
- **61 项普通 + 2 项 doc**，包括持久化、恢复、crash 父测试；3 个 crash child
  入口按原设计 ignored，不冒充新增成功测试。
- **4 项定向 release**：原生拥有权、碰撞/增长/删除、所有 guard 释放后同步 Drop、
  相反调用顺序的跨分区原子性、Keep/panic/重复键/过期等范围。
- 16 个输入及 48 个受保护旧源码/ELF 在 gate 前后未改变。

[实际构建测试回执](audit/f-receiver/integration-validation/attempt-01/BUILD_TEST_RECEIPT.json)
的 SHA-256 为 `f2cce2b7b1e7237e86a1f5b45862486443f86c20c394e06c7819f5063ec2dba4`。
[集成说明](audit/F_RECEIVER_INTEGRATION_GATE.md) 与
[源码差异证明](audit/F_RECEIVER_COMPATIBILITY.md) 给出完整输出和边界。
不需要为接收此研究结果重跑任何已完成矩阵。

**该 gate 是正确性验证，未测量 F8 性能。** F8 的 `capacity() == 0` 与 C1/C2 的
`is_empty()` 在此 Vec 从空开始、只 push、Record 非零大小的路径上语义等价；完整
源码、测试代码与 ELF 身份不同，不因此获得 C2 的性能数字。

## 错误、生命周期与持久化边界

P7 已接受的两个 `insert_if_absent` 拒绝候选锁外同步 Drop 方法与 F7 字节一致，
补丁未覆盖它们。Durable 的最后健康检查先于 rejected Drop，响应前可能发生并发
I/O 错误的既有窗口继续保留。此补丁没有删除 sync 或 before-publication 提交步骤。

逆序释放只覆盖两个正常出口。commit Err、callback panic、获取中途 unwind 继续
使用原 RAII 路径；staged-value 错误析构不被宣称已搬到锁外。原生 callback 构造、
复制和 Drop 的真实成本都包含在相应公开调用内，未换成 ticket 或异步销毁。

## 研究包与证据链

本研究分支根目录的 `src/store.rs` 保持 C1 冻结源码；C2 位于独立
[`unlock-order/`](unlock-order/README.md) 并通过 patch 交付。相对 F7 的
[23+/11− 组合](candidates/combined-retirement-reverse.patch) 与 C2 的生产段相同，
仅用于被测路径核对；**不能作为 F8 patch 使用**。

34 个 callback 与 16 个 scheduler 诊断全部完成、各经独立审计。它们仅定位阶段、
CPU 和调度窗口，不提供正常性能倍率，也不计数第二次 park/wake 或缓存一致性流量。
[完整报告](REPORT.zh_CN.md) 连接诊断解释、Kevy 源码对照和原始证据。

原 C1 282 项计划中，281 条结果可验证、任务 164 已尝试但归档丢失；未补跑。
原 164 条非独占前缀不用于因果采用，与 117 条受保护续段分表。
[全部观察与缺口](MEASUREMENTS_C1.md) 和无损恢复回执保留原始事实。

**本轮到此停止：不晋级通用默认，不开启新的通用锁替换，不重跑挑数，不合并 main。**
