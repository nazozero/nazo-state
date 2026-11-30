# P10 向 F 的最小接收包

**本包是未通过通用采用门的冻结研究候选，不建议 F 合入。** 67 行生产 patch 仅供复核，非生产推荐；完整固定面板与独立审核已完成，结论见本轮最终报告。实际测量源码仍为 `1b8be0e032726016f4327ec70a4fd7781330f3de`，两份 patch 保持冻结字节。

## 固定身份

| 对象 | 固定身份 |
| --- | --- |
| 接收基线 | `654e70c37ac40510df6896f233d74a3d3f445719` |
| 接收基线 tree | `8681cbde47d94150e27232280bf673da60ce2e25` |
| 实际测量源码 | `1b8be0e032726016f4327ec70a4fd7781330f3de` |
| 测量源码 tree | `d894883b9bf742800fb9524adce3ec45107a55f6` |
| 已只读核对的 F9 本地源 | `0315067ab2db031e88f5e73a81ff8d7a663ae543`；本包相关旧文件与接收基线完全一致 |
| 已实际检查的公共 F8 源 | `cb6b816923bd6f074599e7eda7afed3dea2df7d5` |

## 两份 patch

| 文件 | 范围 | SHA-256 |
| --- | --- | --- |
| [core-only.patch](core-only.patch) | 仅 `src/store.rs` / `src/durable.rs`，**67+/0−**，3,462 bytes | `97aae4d5652b76fa796d4364e04ef3babcd2b3cda34e5648a84e77e2551a5e0c` |
| [adoption.patch](adoption.patch) | 上述生产代码、3 个测试文件、README、语义文档及 README 引用的协调证明，8 文件 **709+/7−**，43,897 bytes | `3b15a18912dc34cbc4c2710c71bf622131e2acfb2e9f3e25cccd8113d8ecd764` |

完整 patch 是固定 source 相对固定 receiving baseline 的精确差异，没有为适配某个接收方改写被测方法。它包含 `tests/read_many.rs`、`tests/linearizability.rs`、`tests/ttl_durable.rs`、`README.md`、`docs/semantics.md`，以及 `research/33-read-intent-round10/COORDINATION.md`，确保新增 README 链接有对应内容。

生产改动只有两个新方法及其文档：Store 48 行，DurableStore 19 行。既有方法正文、类型字段、分片表示、锁算法和默认 hasher 均未改变。`src/lib.rs`、`src/journal.rs`、`src/commit.rs`、Cargo.toml、Cargo.lock、rust-toolchain.toml 均与 receiving baseline 逐字节相同；完整 SHA 见 [RECEIVER_CHECKS.json](RECEIVER_CHECKS.json)。

## 实际隔离接收检查

全部检查在本轮新建的临时 copies 中执行；没有修改 F/U 或其他会话目录，没有编译或执行 benchmark。

| 接收内容 | core-only | 完整 adoption |
| --- | --- | --- |
| receiving `654e70c` | `git apply --check` 成功；实际应用后两文件逐字节等于固定 source | 检查成功；实际应用后八文件逐字节等于固定 source |
| F9 本地 `0315067` | 同上 | 同上 |
| 公共 F8 `cb6b8169` | 检查成功；实际应用和反向恢复成功，旧 F8 字节完全恢复 | **按预期不直接适用**：F8 没有 `tests/ttl_durable.rs`，README 的 F9 导航上下文也不同 |

F8 应用 core-only 后不等于完整 F9/P10 的整个生产文件，因为它仍缺 F9 已接收的 Q/T APIs；这不是 read_many patch 丢失或改变了它们。该差别明确保留在 receipt，不能把 F8 接收副本称为被测完整 source。

**core-only 没有 Q/T 前置依赖。** 它只使用 F8 已有的分片共享锁、hash/route、`EntryRef` / `Record::at` 与 durable `healthy`。完整 adoption 的测试补丁则以 F9 生产基线为目标：`tests/ttl_durable.rs` 来自 T 的既有测试基础，其中也使用既有期限 API。Q 的容量回收 API 不是 read_many 的必要条件；不为让 full patch 套用到 F8 再搬入一整套 Q/T 改动。

后续 F 若已改变这些局部方法或文档上下文，应按 hunk 合并并重做接收检查，不用整个文件覆盖后续 F/U/S 工作。本包的隔离 apply 不是接收端重新编译、测试或性能测量；已有测量数字只属于固定 source/ELF。

## 语义边界

- `Store::read_many([&Q; N], FnOnce)` 按原全局分片顺序获取去重共享锁，全部持有到 callback 结束。所有 TTL 使用完整锁集取得后的同一个 `Instant`；重复查询保留输入顺序，可借用 String 的 str 查询，不要求 K/V Clone。
- 只读 API 不建立 `Change` 数组，不抢占写权限。普通 read、独立写和可写 transaction 继续走既有路径；新 API 不会直接加速没有 readonly 多键调用的 workload。
- callback 中的 `&V` 不能随 R 逃逸。原生对象借用期间由实际 guards 保护；新方法不引入 Arc、epoch、退休队列或后台析构，既有 owning return 与同步退休保证保持。
- 写者重叠的物理分片仍需互斥；不同逻辑 key 落入同一分片仍可能受阻。parking_lot 的 pending writer 也会阻止新 reader，所以没有无条件读进展或无饥饿承诺。
- Durable wrapper 与 all-Keep transaction 一样在观察前、返回前各检查一次 journal health，不新增 append/sync，也不让未 sync 的写提前可见。第一次检查后的并发故障仍可能允许 callback 执行，最后检查再返回错误；此原有窗口没有被隐去。
- 内部可变状态、外部别名以及 callback/Hash/Eq/Drop 重入限制保持原有合同。正确性测试、受控进展负控和性能采用门是不同证据，不能相互替代。

架构理由与反例见 [COORDINATION.md](../COORDINATION.md)；本包不重复完整历史研究。

## 实际二进制保全

normal 与 census 两个已编译 ELF 在 [audit/binaries](../audit/binaries/) 原样 gzip 归档。归档操作参与既有 timing flock，不编译、不运行目标；每个解压流 SHA-256 都与对应原 ELF 一致。完整大小、SHA 和 lock 身份见 [ARCHIVE_RECEIPT.json](../audit/binaries/ARCHIVE_RECEIPT.json)。census 有计数开销，不能作为 normal 性能 ELF。该归档保存实际机器码，不代表一个可移植 sysroot 或完整运行宿主。
