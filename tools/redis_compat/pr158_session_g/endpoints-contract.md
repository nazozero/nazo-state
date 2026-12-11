# G：TopK 精确概率端点的完整有限实验合同

本合同在新候选产生任何性能数据前冻结。原 exact-zero 候选在完整功能 Native Memory `decay=1` 出现四对均慢的反例；新候选利用概率恰好为 1 时的确定状态演进。实验直接比较同一 runner 的两个完整构建，不乘旧阶段的比例，不以数学证明代替实际性能。

## 两臂源码

对照为 `6f3e7a0807aafeb78c6c3f14b57a4218d0695649` 的 TopK 概率缓存，候选为 `4540bcad7ca718b87b9b03d1bcb7a20dcf34866f`（tree `3d4783288c8bee22d523f072e4faeef7827450f5`）。controller 从共同基线 `3207c15d75d926846fde6d3e368d4de81a4dca3d`（tree `c91a238e945668baa3a291efc6ee47609bcacc4b`）先仅应用 BASE→CACHE 的 `src/native/probabilistic/topk.rs`，再仅给候选应用 CACHE→ENDPOINTS 的同一个文件。每层校验父提交、文件集合和完整源身份，没有 TWA、Gorilla、capacity、HLL 或服务路由补丁混入。

新候选保留 exact-zero 路径，新增 `decay == 1` 路径。对非空异指纹 bucket，若原计数为 c、amount 为 a，则旧算法每次随机比较必成功，直到 a 次用完或首次替换；恰好消费 min(c,a) 次 SplitMix64 状态推进。a<c 时计数为 c−a，指纹不变；a≥c 时替换指纹并令计数为 a−c+1。逐 row 的状态、最大值与后续 heap 处理保留。零 amount、匹配 bucket 的 wrapping-add、空 bucket 与非 unit 的概率表达式均保持原语义。不使用 epsilon、非 unit 概率单调性假设、固定 amount 阈值或基准名称。

新增 unit 判断只位于非空、异指纹且 amount 非零的碰撞分支，非 unit 碰撞也要承担这次判断；不得提前声称零成本。保留旧八个 oracle，另有四个针对 unit 边界、混合 rows/heap/后续 RNG、最大 amount 与最大 counter 的 oracle。最大 counter 采用显式独立闭式状态与后续随机比较，不执行数十亿步循环。正确性 CI 与本性能研究分别记录，静态合同不是测试通过。

## 必须保留的反面

旧研究 run `48772292795`、artifact `16518833650`，ZIP SHA256 `3a3200032684c66667f8715330d6b91e63fc1b0e8f3353e9777fedbf54d4ebf3`。Native Memory decay-one 的 A/A 通过；A/B 吞吐中位比 0.941413、CPU/command 1.062244、P99 1.316926。四对吞吐分别约 0.979446、0.927566、0.939353、0.943473。全部样本正常达到窗口，不能解释成 WAL cap、零 CPU 或少量样本。旧 zero 判断已在逐 draw 循环外，不能以“移出逐次判断”虚构修复原因。

该反例只说明旧来源的真实退化。新算法的等价性、布局、内存和端到端收益须分别验证。原数据继续归档，即使新候选改善也不删去。

## 固定的 36 格

| 执行面 | Memory（每面六格） | Write 与 Sync（每模式每面三格） |
|---|---|---|
| Native | collision-high、collision-small、matched、decay-one、KV GET、KV SET | collision-high、decay-one、KV SET |
| EmbeddedCommands | 同上 | 同上 |
| TCP | 同上 | 同上 |

总计 Memory 18 格、Write 9 格、Sync 9 格。每格独立四对 A/A（同对照 ELF）与四对 A/B；固定 seed 15813，顺序 AB、BA、AB、BA。A/A 请求 1 秒，A/B 请求 1.5 秒；至少 1,000 个 batch，原每 invocation 15 秒上限、512 MiB WAL cap、四个 warmup batch 不变。吞吐以 command 计、直方图以完整 batch 计，decay-one 的两个命令不能被当作一个命令或两个 sample。

A/A 容差仍为 throughput/CPU/RSS/PSS ±5%，P99 ±15%；A/A 不通过只跳过该格 A/B。所有相邻普通路径控制与所有原始 pair 均保留，不按结果移除。报告完整 source/profile/ELF hash、吞吐、CPU、P99、RSS/PSS、实际样本与时长、持久化后像验证和 WAL 长度。TCP CPU 是既有 runner 的 server CPU 口径，不伪称包含 client CPU。

完整 core features 为 fixed-clock、json、key-watch、persistence、probabilistic、search、timeseries、vector；完整 server features 为 default、probabilistic、sentinel、timeseries、vector。保持同一个 O3/LTO-off/CGU128/debug0 profile、相同 source 路径和两次清理产品构建；这是研究 profile，不冒充生产 ThinLTO 性能。旧 Native screening 的六个默认候选不扩张。

## 持久化与预算

driver SHA256 固定为 `1068c4c3392a9737c6031b34d447265da477571333227a1b0c9080e6bca0ca15`。仅为此前未测量的持久化 decay-one 输入扩展 `source-v1` 白名单，详见同目录 `wal-bound-proof.md` §4。两个 item 长度、k=1/width=1/depth=4 使每个完整后像≤93字节、每次 Put≤125字节；**每 batch 两次更新≤250字节**，setup≤237字节。两臂均使用保守 512B/batch、1MiB setup；high-collision仍只有一次更新，其他形状保持旧预算。

每条实际持久化测量都在计时后验证完整最终状态、关闭重开与 `wal_bytes <= setup + batch_bound * completed_batches`；completed_batches 含 warmup，不重复或遗漏。该上界只代表逻辑 WAL 长度，不冒充设备写放大或断电证明。两臂另有固定 Write/Sync ACK 正控。

总研究预算固定 3,600 秒，workflow 65 分钟，一次 build 上限 1,200 秒。全部 A/A 通过时，请求的测量窗口总和为 720 秒；576 次 invocation 若全部扩展至 15 秒，理论循环窗口为 8,640 秒，尚未计当前 batch 尾部、准备和构建。因此预算是有限资源边界，**不保证所有合法慢窗口可完成**。预算耗尽、WAL cap、失败与未执行格都保留，不能记成完整通过或自动重跑。

## 预检与采用边界

`endpoints_preflight.py` 只核源码/driver 身份、固定调度、旧默认面板、持久化预算与 plan-only 无负载路径；不编译，不启动服务，不提供性能或正确性通过结论。runner 实际结果以其原始 artifact 为准。任何有效改善仍需 A 在最终组合中接合和验证；不自动合并 main，不开另一个 PR。
