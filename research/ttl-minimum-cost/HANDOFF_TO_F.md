# TTL → F：只采用原地期限修改

研究 [#50](https://github.com/nazozero/nazo-state/issues/50)，draft [#54](https://github.com/nazozero/nazo-state/pull/54)。父基线 F7 `ac8f72426d1563c524b933df5c50b9980f461033`；最终生产及公开对照源码 C3 `30c0b49348c69b36f74a5bd006098730a9633ca1`。完整报告与数据是后续制品提交，不改变被测 C3 源码。

## 建议接收的唯一操作

[adoption.patch](adoption.patch)：新增 `Store::set_expiration`、私有发布 hook、`DurableStore::set_expiration`，**71 行生产源码新增，原有源码 0 行删除/替换**。另有 17 行 hook 失败单元测试及必要的 native/durable 集成测试。补丁仅含两个生产文件与两个测试文件，不带入任何基准框架。

补丁 SHA-256：`509521ff047da2e475d8d0f7f2d7eac3316ccd310d402dc7d73d5a441ec07cd9`。对固定 F7 的 `git apply --check`、实际应用、四文件逐字节比较均通过。[应用收据](audit/adoption-patch.json)

删除三个新增块后，两个生产文件逐字节恢复 F7。旧 read/prepared-read/update/remove/transaction/sweep/summary/encode 方法、类型及字段完全不变，没有新增普通操作分支、时钟、timer handle、共享计数或后台线程。这证明没有新增源级工作，不承诺所有二进制布局和环境的计时绝对相同。[独立源审查](ADOPTION_REVIEW.md)

### 接口合同

- `Some(Instant)` 修改绝对期限，`None` 取消；只影响写锁内观察到的当前存活实例。absent/expired 返回 false，不复活旧实例。
- 原生 K/V 不 Clone、不搬移、不重建、不析构；对 live 实例设置过去期限返回 true，后续不可见。取消已永久的 live 实例返回 true。
- 有限旧期限仍需一次新鲜活性观察；相对 TTL 包装还需调用者的 `Instant::now()+Duration`。续期/取消可能留下偏早摘要，旧最小值扫描债务未解决。
- Durable 继续借当前 K/V 写完整 synced Put；已经过去的新期限写 Delete。同步后才更新内存期限；失败不改值/期限/摘要。没有 TTL-only WAL delta，仍支付序列化、WAL 字节及 sync。

## 最终源自身的完整公开路径证据

108/108 行，8192 live keys、256 shards、单线程、64B/4KiB、真实 F7 / Candidate / Kevy 7.0.0 公开接口，独立 throughput/latency、每配置三轮。相对时间转换、真实 facade 和取消＋重设两次调用均计入；每键每字节及期限类别全验证。

| 4 KiB 完整操作，吞吐阶段中位 ns/action | F7 | C3 | Kevy |
|---|---:|---:|---:|
| 相对 TTL 续期 | 537.369 | 108.315 | 363.263 |
| 取消＋续期，两调用周期 | 624.763 | 134.786 | 422.434 |
| 剩余 TTL 查询，既有公开路径 | 108.044 | 115.914 | 101.828 |

4 KiB 续期和取消周期的 F7/C3 观测中位数比分别为 4.96、4.64。源码上的确定收益是去掉重建 V；比值只适用于这份内存、单线程、存活有限 TTL 配置。**查询没有改善**。64B 续期的一轮 C3 P99.9 为 **12137 ns**，F7 三轮为 360–491 ns，不能宣称尾部全面更好。4 KiB 取消＋续期后的整个 Store 析构中位数为 C3 1.077 ms、F7 0.517 ms（范围重叠），也不宣称所有生命周期端点更好。所有 min/median/max、CPU、精确分布、生命周期端点见[报告](REPORT.zh_CN.md)、[汇总](results/external-c3/summary.csv)和[独立审计](audit/NUMERICAL_AUDIT.md)。

最终 C3 的 fmt、strict Clippy、no-default、all-features debug/release 全过；新增 native 5 项、durable 8 项在两种模式均通过。四项远端 workflow 全过，包括完整 native/bytes 和公开 TTL smoke。[CI 收据](audit/c3-ci.json)、[测试日志](audit/api-only-tests.log)

覆盖非 Clone 身份和地址、期限变更、过期不复活、借用等待后的观察、并发 sweep、失败不发布、原期限经过后的 reopen、健康状态，以及确认成功后 kill/reopen。序列化或 sync 内精确跨期限窗口由源码顺序审查支撑，没有专门暂停到每个窗口进行实测；process crash 也不是物理断电认证。

## 不带入 F 的内容

C1/C2 的 lazy clocks、事务引用数组、zero-budget/cursor sweep 组合均不采用；成熟 indexed heap / Tokio wheel 只作为强控制，不替换默认结构。较早 891 行全部保留，另加最终 108 行，**本研究 999 行全部结束，无运行或排队中的实验**，恢复时不要重跑已完成矩阵。

后来 #51/P8 披露早期未持共享锁，我方持锁不能证明当时互斥。早期时间比只作描述性观测，不作为确定的加速或退化归因；精确扫描工作量、源码和语义事实另列。C3 实际于 2026-11-30 01:22:39–01:22:51（Asia/Shanghai）在两项更正后持共同锁完成，仍受共享 guest/#35 物理独占和 PMU 边界约束。[协调记录](COORDINATION.md)

没有新的 Redis/Valkey 服务性能结论，没有同步持久化性能优势结论，也没有“全面超过 Baseline/Kevy”的结论。存活有限 TTL 查询的写锁/双时钟、无 TTL 事务的无条件采样、持久化 untimed 编码、旧最小值债务仍是明确成本；本轮以完整证据只交付一个独立有用的操作。
