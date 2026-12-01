# 给 F：可选持久化的最小交付与采用条件

**交付结论：保留现有 Memory/强持久化基线；将 A2 作为必须显式选择保证的研究 API 交给 F。当前不提升默认，不替换严格强路径，也不降低 S 的强持久化性能目标。** 本轮有限实验已结束；本文列出可执行交接条件，不再追加矩阵。完整结果见 [REPORT.zh_CN.md](REPORT.zh_CN.md)。

## 1. 先固定代际与源码身份

| 身份 | 固定提交 / 证据用途 |
|---|---|
| 共同 Memory/严格强基线 | `af3f425c13d345e168eddb91dec60ee53baee237` |
| A1 原核心 | `925a0e7b12674ee8a19c16886a885c6c44a4b1a5`；原 v4 及其独立跟进不能标成 A2 |
| A2 公开核心 | [5729c1784b0f0784243f1eed4b6b7be11565305c](https://github.com/nazozero/nazo-state/commit/5729c1784b0f0784243f1eed4b6b7be11565305c)；增加显式同步策略 |
| A2 历史测量冻结身份 | `7d7c39bd55708e81141c93fc29c9494973ffaa5e`；原测试、60 项政策对照及 4 次崩溃收据保留当时身份，通过源文件 SHA 对应公开交付 |

F 应先按 [A2 源码审计收据](validation/a2-source-audit.json)和 [正确性门收据](validation/explicit-sync/gates.json)核对实际源码，不用当前默认分支代替共同基线，也不修改历史收据中的提交或 ELF。各代际的 harness、命令与哈希按 [REPRODUCE.md](REPRODUCE.md)选择，A1 与 A2 结果不混池；PR/最终证据包身份由总交付另行固定。

实现只有同一个 `Store`、共享 codec/恢复格式和一个 Async WAL writer。Memory 不创建队列或 worker；原严格强路径仍先 sync 再发布，不构造 Async 状态。原 Store、Committer 与 `Journal::append_batch` 保留；A2 又保留 A1 的完整 Store/Committer/Journal/Durable 源字节。它们是结构及源码证据，不能替代端到端回退门。

## 2. 调用方必须选择两个独立维度

第一维是确认：`Accepted` 只确认原子内存发布与准入，`wait_written()` 确认完整前缀已写入 OS，`wait_durable()` 确认该前缀的 sync 成功。后两者都不能撤销已经发生的提前内存可见性；需要同步前不可见时继续用原 `DurableStore`。

第二维是后台策略：

| 策略 | 普通写入窗口 | 健康额度含义 | durable 请求 |
|---|---|---|---|
| `EachBatch`，默认 | 每个自然批 write 后 sync | A−D；sync 后释放 owned buffers/额度 | receipt 等待固定前缀 |
| `OnBarrier`，显式 | write 成功并释放 owned buffers 后可继续；不自动 sync | A−W；不限制 A−D | `wait_durable(t)`、公开 `barrier()`、finish/关闭请求同步 |

```rust
use nazo_state::{AsyncOptions, AsyncStore, AsyncSyncPolicy};

# fn example(path: &std::path::Path) -> std::io::Result<()> {
let options = AsyncOptions {
    sync_policy: AsyncSyncPolicy::OnBarrier,
    ..AsyncOptions::default()
};
let store = AsyncStore::<String, Vec<u8>>::open(path, options)?;
let accepted = store.insert("message/1".into(), b"hello".to_vec())?;
accepted.receipt.wait_written()?;
// Only when the application requires stable-storage confirmation:
store.barrier()?.wait_durable()?;
store.close()?;
# Ok(())
# }
```

公开 `barrier()` 捕获 A 并主动请求这个固定前缀的同步；返回本身不等待 I/O。内部 read/all-Keep fence 仅捕获先驱覆盖范围，`status()` 也是被动观察；它们不暗中触发 OnBarrier 同步。worker 对已写的请求前缀可在空闲时同步；有限批末已有 durable 请求时同步其固定末尾，不追赶后来增加的 A/R。较高 R 可能使旧票据先经过一个有限后续批，不能无限延期。[必要关系与证明](FIRST_PRINCIPLES.zh_CN.md)、[A2 实现合同](EXPLICIT_SYNC_RESULT.md)

**容量与丢失风险必须原样暴露给应用。** OnBarrier 的 16 MiB/4096 上限只约束 A−W 的保留编码队列，不约束 A−D、秒级损失窗、内核 dirty pages、总 RSS 或 WAL 磁盘增长。没有显式屏障时 D 可以无限期不变；选择者允许最近 D 之后的未确认数据在机器/掉电故障中丢失。没有在线 checkpoint，必须接受有界运行期/停机维护或另行完成空间治理，不能宣称无限持续吞吐。

## 3. 成功、背压、故障和退出的接入要求

- `WouldBlock`/编码失败发生在发布前；不要把任意带副作用的 FnOnce callback 自动重试。应用决定拒绝、排队或等待，并把实际重试 CPU/逻辑延迟计入服务成本。
- Accepted 后的后台失败不回滚已被观察的内存，也不能改报“从未应用”。未确认 receipt 返回真实失败/不确定性；已经建立的 W/D 不被后续错误撤销。需观察 receipt/status 或后续操作错误。
- ENOSPC、部分写、sync 错误或 worker panic 关闭后续准入及普通读取，唤醒等待者；失败 live handle 仍保留目录锁。安全处理空间后关闭、恢复，再按业务幂等性补偿；未 ACK 事务也可能恢复。
- `finish()` 等待调用时固定 A，不关闭准入；`close()` 关闭并确认最终前缀。Drop 排空、最终同步并 join，但不能返回错误；需要确认结果的调用者使用显式 finish/close。底层 I/O 停顿时没有关闭硬时限。

debug/release 全 features 各 **100 passed、0 failed**，memory-only **42 passed**；Clippy `-D warnings` 与格式门通过。两个完整套件各保留 5 个具名 ignored 入口，其中包括子进程 fixture 和未重跑的外部目录同步验收入口。门控测试覆盖 idle barrier、固定旧前缀、write 后额度回收、旧 W/D、失败目录锁、Drop 最终同步和完整 Store 依赖事务恢复。[完整计数](validation/explicit-sync/summary.json)、[独立源码审计](AUDIT.md)

## 4. 已经获得的收益及必须一起交付的反证

下表是 A2 同一新 ELF、同 cell/pass/round 的 **OnBarrier/EachBatch 三对比值的中位数**。吞吐和 CPU 都包含最终同步排空，CPU 分母为成功操作且包含拒绝尝试的成本；没有与 A1 跨代求比。

| 确认 / callers / 值大小 | 排空计入吞吐比 | 排空计入 CPU/成功操作比 |
|---|---:|---:|
| Write / 1 / 64 B | 24.392 | 0.275 |
| Write / 1 / 4096 B | 13.371 | 0.390 |
| Write / 4 / 64 B | 17.885 | 0.363 |
| Write / 4 / 4096 B | 7.509 | 0.649 |
| Async / 4 / 64 B | 1.467 | 0.607 |

60 项政策观察的独立重算为 60,991 检查、0 差异。它支持为明确只要求 Write 的这些有限负载删除未请求的每批同步成本。**Async 的 P95/P99/合格 P99.9 在三个延迟配对中全部恶化**，中位比分别为 2.326/1.911/1.778；它们仍是 fail-fast 下的成功样本尾部。Write 的 EachBatch 延迟人口均未达到 P99.9 样本门，所以没有合格的 Write P99.9 政策比较。[政策原始汇总](results/sync-policy-v1/analysis/paired-summary.json)、[独立数值审计](MEASUREMENT_AUDIT.md)

4 次新的 OnBarrier SIGKILL 中 D 均为 0；9,188 个完整 ACK 全部恢复，每例再恢复一笔未 ACK 事务。恢复前原字节、CRC、完整双 Put payload、先驱和最终 exact cardinality 独立检查通过。**这不能推导掉电无损、硬时间损失窗或非零 D 的物理硬件保证**；4 个原始尾部也均为空，没有新增非空 torn-tail 覆盖。[崩溃审计](validation/a2-crash-audit.json)

## 5. F 的采用门与本轮停止条件

1. **按需引入实验 API，不自动晋级默认。** 应用必须明确选择确认级别、后台同步策略、故障补偿与容量维护；既有强用户继续使用严格强路径。
2. **保留普通内存回退门。** A1 的 write/4/64 吞吐配对为 0.894/1.387/0.700；源码相同、A2 正确性通过或 OnBarrier 快速，都不能关闭这个端到端门。RandomState 映射是未排除混杂，不是已证明原因。[回退限制](REGRESSION_LIMITS.md)
3. **保留官方强控制与 S 目标。** 本轮没有建立击败官方强持久化控制的结论；例如 A1 的对应单元仍落后于官方 Kevy Always。Redis/Valkey 的 TCP 部署结果、Kevy staging 语义和 native direct-call 必须继续分开。弱确认/较少后台同步的收益不计作强 Sync 达标。[官方合同](COMPETITOR_SEMANTICS.md)、[完整报告](REPORT.zh_CN.md)
4. **禁止扩大证据外推。** 2 秒政策窗口、30 秒完整路径及有限 crash/fault 结果都不等于磁盘有界稳态、所有并发交错或掉电验证。S/P 的任何后续组合都须重新保持可见先驱的恢复闭包，不能直接搬用先 durable 后发布的并行 lane 证明。

本轮实现、完整路径正确性、有限收益和反例一并固定；不继续追加寻优实验，也不以改变确认保证代替未满足的采用门。
