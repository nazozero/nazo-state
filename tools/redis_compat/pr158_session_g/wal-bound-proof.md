# G 下一 cohort：`source-v1` 逻辑 WAL 上界证明

这是基于冻结源码和已声明输入的格式推导，不是性能实测或从观测最大值拟合的预算。当前已经运行/完成的 cohort 继续保留原始预算与全部结果；本文件不改变其归因。

## 范围与前置条件

- 冻结产品基线：`3207c15d75d926846fde6d3e368d4de81a4dca3d`。相关候选不修改普通 WAL 或以下编码布局。
- driver SHA256：`1068c4c3392a9737c6031b34d447265da477571333227a1b0c9080e6bca0ca15`。只接受其中指定的 `kv-set`、`hll-refresh`、`topk-collision-high` 输入形状，以及下文独立证明的 `topk-decay-one` 两次更新形状。
- 每个 cell 是新建的独立目录，DB 0，普通单文件 WAL；没有 TTL、no-evict 设置、索引/schema/observer 写入扩展、额外客户端写入、MULTI 或脚本。
- 完整功能仍然编译。空数据集没有 Search 索引，`native_indexed_update`/`borrowed_update` 的空索引分支只提交原键，不额外持久化索引元数据。这是输入状态约束，不是关闭能力。
- 所谓字节上界仅指 `state.wal` 的逻辑长度；不声称等于文件系统分配量、设备写放大或总 I/O。
- SET 的物理值不发生字符串转义；HYLL 的首字节为 `H`；TopK 使用原生 Sketch 编码，不能再把它当字符串加一次 escape。

Native 与 EmbeddedCommands 使用 `PersistentStore::open_with_shards_and_clock`；TCP `Persisted::open` 也走该入口，其新目录 `_parallel=false`，因此使用普通 WAL。DB 0 的三个 ASCII 键不增加数据库前缀。

## 通用 frame 公式：完整后像与元数据全部计入

`src/journal.rs` 定义文件 magic `NZSTATE1` 为 8 字节。每条 frame 有 20 字节头：长度 8、长度反码 8、CRC 4。短 Write 路径的 128 字节栈缓冲区只写有效部分，不是磁盘记录补齐。

`src/durable.rs` 的 `Operation::Put` / `encode_put` 使用 Postcard 1.2.0。设 `L(n)` 为其无符号 varint 字节数，物理键和值长度为 `k,v`，单 Put 无 TTL frame 为：

```
20 + L(1) + L(Put-tag=0) + L(k) + k + L(v) + v
   + 1 (Option::None TTL) + 1 (no_evict bool)
```

单 Delete frame 为 `20 + L(1) + L(Delete-tag=1) + L(k) + k`。

以下键、值和操作数都小于 128，因此各 varint 为 1 字节。`no_evict=false` 和 `expires_at=None` 仍分别计入 1 字节，没有删除元数据。同步/非同步、写合并和 I/O leader 调度不增加额外每 frame 字段。

## 1. `kv-set`：124 字节 / batch

driver 使用 `g:kv`（4 字节），两个不同的 32 字节 ASCII 值。每个 batch 为 `SET Y; SET X`，不是同值 no-op。

```
每 SET = 20 + 1 + 1 + 1 + 4 + 1 + 32 + 1 + 1 = 62
每 batch = 2 * 62 = 124
新目录 setup = magic 8 + missing DEL 0 + SET X 62 = 70
```

最终 GET 和重开检查不写 WAL。下一 cohort 建议保守采用 **256 字节 / batch、setup 1 MiB**。

## 2. `hll-refresh`：至多 132 字节 / batch

driver 在计时前验证 one-item fixture 为 sparse，并逐字节核对冻结父版本的完整 dirty/clean HYLL。一个非零寄存器的 canonical sparse body 最多为：前导零段 2 字节、非零段 1 字节、尾部零段 2 字节。加固定 16 字节头，物理值 `v <= 21`。PFCOUNT 更新头内固定 8 字节缓存，不改变长度。

键为 `g:hll`（5 字节），每 batch 为 `DEL; PFADD; PFCOUNT`：

```
Delete = 20 + 1 + 1 + 1 + 5 = 28
PFADD 完整 Put 后像 <= 20 + 1 + 1 + 1 + 5 + 1 + 21 + 1 + 1 = 52
dirty PFCOUNT 完整 Put 后像 <= 52
每 batch <= 28 + 52 + 52 = 132
新目录 setup <= magic 8 + PFADD 52 + PFCOUNT 52 = 112
```

setup 中 missing DEL 与 GET 不写 WAL。最终检查先比较缓存原始字节，再执行 cached PFCOUNT，禁止用读取时修复来掩盖漏写；在成功路径中两者均不新增日志。下一 cohort 建议同样采用 **256 字节 / batch、setup 1 MiB**。

**不能把这个上界推广到任意单元素输入。** 某些 hash rank 会使实现切到 dense。若没有既有 sparse fixture 合同，应使用 12304 字节 dense 后像推导的更大边界：两 Put 加一 Delete 至多 24700 字节。若 driver/输入/编码合同变化，必须重新声明上界。

## 3. `topk-collision-high`：至多 125 字节 / batch

固定 `k=1,width=1,depth=4`；只出现 `heavy-owner`（11 字节）和 `collision-item`（14 字节）。这个长度证明不需要假定概率恰好为零，也不需要固定 heap 一直不替换。

`Sketch::encode` 与 `TopK::encode` 的物理后像上界：

| 字段 | 字节 |
|---|---:|
| Native Sketch escape + kind | 2 |
| k / width / depth，三个 u32 | 12 |
| decay f64 | 8 |
| 完整 RNG u64 state | 8 |
| bucket byte-array 的 u32 长度 | 4 |
| 1 × 4 个 bucket，每个 fingerprint/count 各 u32 | 32 |
| 一个 heap member 的 fingerprint/count/present | 9 |
| 最大 item 的 u32 长度 + 14 字节正文 | 18 |
| **合计** | **93** |

键 `g:topk` 为 6 字节。每个 batch 一次 INCRBY，`sketch_update` 最终提交一次完整 Put：

```
frame <= 20 + 1 + 1 + 1 + 6 + 1 + 93 + 1 + 1 = 125
```

计数和 RNG 改变仍保持固定字段宽度。Native 在创建时设置一次 seed，TCP 命令在更新内部设置自己的 seed；两条路径持久化的 RNG 字段都是上述已计入的 8 字节，不需要另一个 seed frame。

空 TopK 后像为 75 字节，创建 frame 为 107；放入 11 字节 owner 后的后像为 90，frame 为 122。新目录 setup 为 `8 + 107 + 122 = 237` 字节。下一 cohort 可保守采用 **512 字节 / batch、setup 1 MiB**。

**不适用于 width=256 的 `topk-matched`，也不适用于任意长 item、更多 heap 成员或每 batch 多次更新。** 对不在白名单中的 workload 保留原有保守上界。

## 4. `topk-decay-one`：至多 250 字节 / batch

这是 exact-endpoints 后续研究新增的限定形状。driver 没有修改：仍为 `k=1,width=1,depth=4`、相同的 11/14 字节两个 item、相同的固定字段编码；唯一概率参数为 `decay=1`。每个 batch 顺序更新 INTRUDER，再更新 OWNER，**共两次 INCRBY**。每次都允许 heap 替换，完整后像仍不超过上述 93 字节，单个 Put 不超过 125 字节。

```
每 batch <= 2 * 125 = 250 字节
setup <= 8 + 107 + 122 = 237 字节
```

第二次更新、所有 RNG/counter 字段与 heap item 正文均已计入，不能借用 high-collision 的单次更新 125 字节界。本研究预声明两臂均使用 **512 字节 / batch、setup 1 MiB**，仍保留 512 MiB 全 WAL cap。新端点源码只改碰撞状态演进，不改编码、一次更新提交次数或 WAL 格式；该界不依赖是否命中新捷径。白名单以外的多次更新、width=256、长 item 或任意 heap 仍不适用。

## 下一 cohort 的检查方式

预先声明 `source-v1` profile，所有对照/候选使用相同规则，不以测量结果或观测最大长度调参；旧默认 profile 不变。白名单外回退原上界，不能把 setup 1 MiB 直接套到 4096-element dense HLL 的多次 PFADD 初始化。

每条成功运行的结果在计时之外验证：

```
actual_state_wal_bytes <= setup_bound + batch_bound * completed_batches
```

`completed_batches` 已包含 warmup，不能遗漏，也不必重复加一次 warmup；一个 histogram sample 是一个 batch，KV 的两个 SET 不能只计一个 frame。

同时保留 WAL magic、实际逻辑长度、声明的 profile、两个界、样本数和完整 driver/source 身份。超过界时标为预算证明失效并保留失败，不能抬高界后继续当前实验。该检查不是新的性能测量，也不是断电持久化证明。

在原 512 MiB cap 和四个 warmup 下，预声明的 1 MiB setup + 256B batch 最多容纳 2093052 个测量 batch；512B TopK batch 最多 1046524 个。仍保留原有时长/最少样本/硬时限等独立条件。

## 可追溯源码

- [普通 WAL 与 frame 写入](https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/src/journal.rs)
- [Operation、encode_put、append、普通 WAL opener](https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/src/durable.rs)
- [Native 字符串表示、set/edit](https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/src/native/mod.rs)
- [数据库物理键](https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/src/database.rs)
- [HLL 编码和 cache refresh](https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/src/native/hyperloglog.rs)
- [Sketch 编码和单次 update 后像](https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/src/native/probabilistic.rs)
- [TopK 字段布局](https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/src/native/probabilistic/topk.rs)
- [TopK blob 的固定 u32 长度前缀](https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/src/native/packed.rs)
- [完整构建空索引更新分支](https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/src/native/search/order.rs)
- [TCP / Embedded 持久化入口](https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/crates/nazo-state-server/src/engine.rs)
- [TCP TopK seed 与单个 sketch_update](https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/crates/nazo-state-server/src/commands/probabilistic.rs)
- [锁定的 Postcard 版本](https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/Cargo.lock)

同目录 `wal-source-v1-receipt.json` 保存本地实际读取的源码与 driver SHA256；没有运行编译、driver 或性能负载。


# G 下一 cohort：固定 32 点 TS upsert 的逻辑 WAL 上界

这是冻结源码的格式推导，不是运行基准，也不从现有实测 WAL 最大值拟合。它补充 `wal-source-v1-proof.md`，不改变已运行 cohort 的预算或归因。

## 唯一适用形状

产品基线为 `3207c15d75d926846fde6d3e368d4de81a4dca3d`；driver SHA256 为 `1068c4c3392a9737c6031b34d447265da477571333227a1b0c9080e6bca0ca15`。白名单仅为 `ts-upsert-regular` 和 `ts-upsert-irregular`，且 `POINTS == 32`。

每个样本/batch 顺序执行 16 条 TS.ADD：8 个已有时间戳分别改成 alternate，再改回原值。`g:series` 是 8 字节 ASCII 键；初始 32 个时间戳均唯一递增。TS.CREATE 指定 COMPRESSED、CHUNK_SIZE 4096、DUPLICATE_POLICY LAST。没有 labels、rules、source/latest、retention、TTL、no-evict、索引/schema/observer 写入扩展、额外客户端、MULTI 或脚本。每个 cell 新目录、DB0、普通单文件 WAL；完整功能仍编译。

该白名单不覆盖 append lifecycle、其他 POINTS、导入/RESTORE、已有非规范 chunk 或有 compaction rule 的时序。查询 workload 的 setup 也不能自动套用此边界。

## 编码上界

`Chunk::append` 的第一个样本仅写入固定 header。每个后续样本中，timestamp 最坏为 6 位 prefix 加 64 位 delta-of-delta，即 70 位；value 的新 XOR window 最坏为 1 + 1 + 5 + 6 + 64 = 77 位。因此不依赖具体浮点值、时间戳规则性或压缩率，每个后续样本最多 147 位。

32 点的有效数据位数最多为 `31 * 147 = 4557`；按实际编码的 64 位 word 向上补齐为 `ceil(4557 / 64) * 8 = 576` 字节。所有数据始终放得进 4096 字节 chunk。已有时间戳替换走 rebuild，不增加点数；rebuild 从空有效 payload 重建，容量维持 4096，不满足 upsert 的 `size > 1.2 * chunk_size` 拆分条件。因此任意次数重复 batch 后仍然只有一个 chunk，也不会累计旧 payload。

| 已持久化字段 | 最大字节 |
|---|---:|
| Series 固定字段，含 tag、retention、chunk_size、flags/policy、ignore、空 label count、sample count、last timestamp/value、chunk count | 60 |
| 一个 compressed chunk 的 10 个 u64 header 字段 | 80 |
| chunk data 的 u32 长度 | 4 |
| 已初始化的有效 payload（含 word 尾部补齐） | 576 |
| **完整原生后像** | **720** |

CHUNK_SIZE 4096 是容量元数据；未初始化容量不写入原生值。2 KiB 完整后像预算有严格余量。TWA 候选只改聚合计算；capacity 候选只改 Vec 的容量规划，原有每个序列化字段与 chunk encoder 未变，因此不影响此长度证明。

## 一次更新为何只有一个后像

`Native::ts_add` 最终生成一次 `Change::set(view.encode())`。`rules::ts_edit` 先读取 destinations；无 rules 时 `dests.is_empty()`，直接提交 `self.edit`，不会进入多键 compaction transaction。公开 TS.ADD/TS.CREATE 调用同一 native 方法。空 Search 索引状态只持久化原键，不能凭空生成其他索引行。

WAL 格式使用基线 journal + Postcard 的完整 Put 后像；没有 TTL 仍计入 Option::None 的 1 字节，no_evict bool 仍计入 1 字节。720 字节 value 的 Postcard 长度占 **2** 字节，不能沿用小 value 的 1 字节假设：

```
每 Put <= 20 (frame header) + 1 (slice length) + 1 (Put enum)
          + 1 (key length) + 8 (key)
          + 2 (value length) + 720 (whole value)
          + 1 (None TTL) + 1 (no_evict)
        = 755 bytes
16 条更新 / batch <= 16 * 755 = 12080 bytes
```

新目录 setup 中 missing DEL 不写，empty TS.CREATE 为 128 字节 value、163 字节 frame；32 次初始 TS.ADD 每次不超过 755 字节。含唯一 8 字节文件 magic，setup 至多 `8 + 163 + 32 * 755 = 24331` 字节。最终 TS.RANGE 与重新打开后的只读核对不写日志。

## 下一 cohort 保守声明

建议只对上述两 workload、`POINTS==32` 使用 `setup=1048576`、`batch=32768` 字节。其他输入保留 legacy 上界。512 MiB 总 WAL 预算和 4 warmup batches 下，最大 measured batches 为 16348；若时间目标仍未达到，应保留该格无结论，不动态扩大或按观测重新挑选预算。

计时结束后检查 `wal_len <= setup_bound + completed_batches * batch_bound`；completed_batches 已含 warmup，不能重复相加，也不能把 16 commands 当作 16 batches。同时保留实际 WAL magic/长度、POINTS、源码与 driver SHA、预算 profile。若越界，判本证明/输入合同失败并保留证据，不放大上界后继续运行。

这里只约束 state.wal 逻辑长度，不约束文件系统 allocation 或设备写放大。Native、EmbeddedCommands、TCP 均适用本形状，但各 surface 的性能仍须分别真实实验。

## 冻结原始来源

- Series metadata、ts_add/upsert/header：<https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/src/native/timeseries.rs>
- Gorilla bit fields、rebuild、word padding、chunk encoding：<https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/src/native/timeseries/chunk.rs>
- 无 rules 的单键提交：<https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/src/native/timeseries/rules.rs>
- 公开命令至 Native 的映射：<https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/crates/nazo-state-server/src/commands/timeseries.rs>
- WAL frame：<https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/src/journal.rs>
- Put 操作序列化：<https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/src/durable.rs>

对应 receipt 记录以上及共享路径的实际 Git object 内容 SHA256，未执行编译、服务或性能负载。
