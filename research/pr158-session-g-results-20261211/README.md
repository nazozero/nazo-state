# PR #158 · 会话 G：首轮完整结果与反例

记录时间：2026-12-11 11:41 UTC。本目录只保存已经发生的实验和正确性观察；后续研究单独归档，不覆盖本轮。A 负责接合，G 没有另开 PR、合并 main 或直接改写 #158。

**结论：TWA、TopK 概率复用、TimeSeries 编码容量进入完整服务路径复验；Gorilla word I/O 因真实退化不建议采用。HLL 缓存命中收益显著，但写入和 Sync 反面仍须关闭，尚不声明全路径帕累托。** TopK 精确零推进有极端碰撞收益，同时保留普通 KV 尾延迟反面。

## 如何核查

`raw/` 保存四个 GitHub Actions 原始 ZIP 的全部字节。没有剔除不利运行、原始失败、构建日志或已有汇总，也没有用重新打包的文件冒充原 ZIP。`archive-index.json` 固定 artifact ID、完整 SHA256 与大小。

```bash
python3 review/verify.py --evidence-dir . --output /tmp/nazo-g-first-study-review.json
```

复核器已从证据目录之外实际执行，通过 38,986 项检查：209 格、1,216 条运行及全部直方图，70 格 A/A、63 格 A/B，7 格依原 A/A 门未执行的 A/B 全部保留。它只读 ZIP，重新计算运行指标、直方图分位数和配对比率，不编译或启动服务。完整复算输出存为 review/verification.json.gz。退出成功表示保存的证据与复算一致，不能把原失败 job 改判为成功。`first-study-paired-cells.csv` 包含全部 63 格已执行 A/B 摘要；原 A/A、未决格、每一对和绝对测量仍在 ZIP 与复核输出中。

`review/native-screen-independent-audit.json` 和 HLL 两份独立审计保留首次核对结果。`review/native-recompute.py` 是首次执行的原审计脚本，含原工作区/Git 对象路径，供追溯；可移植入口是上述 `verify.py`。原审计另将产品 patch、Cargo manifests 和完整 source-manifest 与指定 Git 提交逐字核对。ZIP 不含 ELF 本体，保存的是 runner 计算的 ELF 哈希和构建关联；没有声称在下载后重新哈希不存在的二进制。

| 原始观察 | Run | 结果与范围 |
|---|---|---|
| Hosted smoke | 48762154898 | 24 条极短运行；6/6 ACK 后重开控制。只证明有限功能，不能作性能。 |
| HLL 完整服务构建 | 48764248662 / full-hll | 528 条运行；33 格 A/A，27 格 A/B；6 格未决保留。 |
| Native 算法筛选 | 48764248662 / native-screen | 640 条运行；37 格 A/A，36 格 A/B；1 格未决保留。 |
| TopK zero 首次完整路径尝试 | 48764248662 / full-topk-zero | 24 条 control smoke 运行后摘要除零失败；精确零候选没有构建或计时。 |

## 冻结来源与测量合同

首轮父版为 `3207c15d75d926846fde6d3e368d4de81a4dca3d`，tree `c91a238e945668baa3a291efc6ee47609bcacc4b`。main 为 `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`。11:33 UTC 已再次读取最新 PR `ff77e624151ad976ce7ef4440fe2a95b3e96c507`，其新增 JSON 服务边界在接合时保留，未偷偷替换这轮因果基线。

Rust 1.100.0；研究构建使用 O3、LTO off、debug 0、CGU 128。默认 ThinLTO 的正确性运行另列，不能混成同一性能 profile。每个 panel 的控制与候选在同一 runner、相同绝对 source/target 路径依次重新构建，保留实际 features、fresh 状态、源码 patch、driver 和产品 ELF 身份。

完整 core features 为 `fixed-clock,json,key-watch,persistence,probabilistic,search,timeseries,vector`；父版服务 Cargo 记录为 `default,probabilistic,sentinel,timeseries,vector`，JSON/Search/Lua 在这一父版已由依赖启用。Native 筛选只有 core 构建，不能冒充完整 server 构建；HLL full 另覆盖 Native、EmbeddedCommands 和 TCP。

每个性能格 4 对均衡 AB/BA/AB/BA，A/A 1 秒、A/B 1.5 秒，至少 1,000 个批次，最长 15 秒。预先固定的 A/A 中位比率门为吞吐/CPU/RSS/PSS ±5%、P99 ±15%。先校准再执行该格 A/B，不扣噪声、不剔除不利样本、不把不同 runner 的绝对值合池。四次配对是有限证据，并非尾延迟长期稳定性或跨机器普遍收益证明。

本文比率均为“候选 / 对照”的逐对比率中位数。吞吐/CPU 依冻结 driver 的 commands 计数；primary_commands 同时保留。P50/P99 是原完整批次延迟直方图的 nearest-rank 上界，不冒充未量化的逐命令延迟。吞吐越高越好；CPU、P99、RSS/PSS 越低越好。HLL TCP CPU 仅计服务进程，本轮未计客户端 CPU，不能据此宣称整机 CPU 收益；Native 协议后续研究会分别记录两服务和客户端成本。

## HLL：缓存读取收益与写入反面同时保留

候选 `e87f0f643264cc73960f729c7283587175644a1e` 直接以 3207 为父，仅修改 HLL。有效 dense 缓存不再展开 16,384 个寄存器；sparse 缓存仍检查全部 run。p=14、dense 6-bit 布局、HYLL 编码、估计、TTL 与 WAL 语义均不改。PF* 仍为基础 Redis 能力，不借关闭 Probabilistic 模块获得数字。

| Memory 工作负载：吞吐比率 | Native | EmbeddedCommands | TCP |
|---|---:|---:|---:|
| dense 缓存 PFCOUNT | 99.7886× | 19.8736× | 5.62359× |
| sparse 缓存 PFCOUNT | 2.51470× | 1.55218× | 1.06206× |
| 每轮重新建值并刷新计数 | 0.999398× | 0.999591× | 1.00056× |
| 已有元素 PFADD | 0.999760× | **0.949255×** | 1.000068× |
| 缺失键 PFCOUNT | 0.990396× | 0.998476× | **0.971666×** |
| 普通 KV GET | 1.013257× | 1.008177× | 1.001874× |
| 普通 KV SET | 0.997601× | 0.998647× | 1.006771× |

| dense 缓存 PFCOUNT 绝对中位数 | Native | EmbeddedCommands | TCP |
|---|---:|---:|---:|
| 吞吐，对照 → 候选，ops/s | 57,662 → 5,754,020 | 54,998 → 1,092,577 | 18,177 → 101,966 |
| CPU，对照 → 候选，ns/op | 17,341.9 → 173.8 | 18,182 → 915.25 | 44,735.6 → 9,793.0 |
| P99，对照 → 候选，µs | 24.455 → 0.113 | 26.183 → 0.8805 | 69.919 → 17.991 |

收益来自省去缓存命中的重复解码；不适用于首次计算、频繁失效或所有 HLL 命令。Native dense PSS 从 5,026.5 到 5,269.5 KiB，因此不是常驻内存全面改善。

必须保留的反面：

- EmbeddedCommands Memory PFADD：吞吐 0.949255×、CPU 1.05653×、P99 1.13438×。四对吞吐约 0.8981、0.5541、1.0004、1.0007；不能删除前两对后称无退化。
- EmbeddedCommands Sync 刷新：吞吐 0.959165×、CPU 1.069228×、P99 1.013889×，四对吞吐均负面。
- TCP 缺失键：吞吐 0.971666×、P99 1.08343×。
- 五格 Write A/A 因原保守 WAL 运行次数上限未达到时间门而未进入 A/B；Native Sync 刷新 A/A 的 CPU 1.05625× 超门。它们是未决，不是性能通过。

144 条实际持久化运行完成重开核对，其中 HLL 相关 64 条：父版 56，候选只有 EmbeddedCommands Sync 4 和 TCP Sync 4。另 80 条是 KV（父版 64、候选 16）。早期文字摘要误写为 HLL 72 / KV 72，此处已按原 ZIP 逐条和真实 source patch 更正；原始数据没有改动。12/12 独立耐久控制仅覆盖 TS 17 个样本、TopK 与 KV，不能扩成 HLL Write 证据。

因此已冻结新的 six-pair 风险面板，覆盖这些反面及原未完成的 Write，不重跑已完成缓存命中格。首次结果不会因后续结果改变而删除。

## Native 筛选：接受方向与明确否定

| 因子与工作负载 | 吞吐比率 | CPU 比率 | P99 比率 | 本轮判断 |
|---|---:|---:|---:|---|
| TopK 概率复用，高碰撞大增量 | 27.589788× | 0.036246× | 0.037244× | 进入完整服务路径复验 |
| TWA，规则时间序列 | 1.555172× | 0.64288× | 0.69550× | 进入完整服务路径复验 |
| TWA，不规则时间序列 | 1.312257× | 0.76205× | 0.78205× | 同上 |
| TWA，长 NaN 尾部 | 1.166650× | 0.85716× | 0.89678× | 同上，反向扫描成本保留 |
| 精确编码容量，不规则追加 | 1.150224× | 0.86944× | 0.78423× | 进入完整服务路径复验 |
| Gorilla word I/O，规则范围读取 | **0.769530×** | **1.299509×** | **1.232116×** | **不建议采用** |
| TopK 精确零推进，相对已复用概率版 | 7.934660× | 0.126027× | 0.114879× | 极端边界有收益，普通路径反面待验 |

TopK 概率复用在小碰撞、命中、decay=1 的吞吐分别约 1.01477×、1.00905×、0.98561×；KV GET 0.99246× / P99 1.04945×，KV SET 0.98936× / P99 1.08646×。没有把大增量路径放大为所有 TopK 的收益。

TWA 保留原邻接段和浮点计算顺序，以流式迭代去掉临时 Vec。Native 测量通过公开 `ts_read_samples` 获取并物化样本，再调用公开 `weighted_average` 处理各桶；EmbeddedCommands/TCP 复验走正常 TS.RANGE AGGREGATION，二者调用范围明确区分。

容量候选的规则 upsert 1.01546×、不规则 upsert 0.999435×；没有把追加收益外推到全部写入。计算容量需要元数据遍历，这个成本也在计时范围内。

Gorilla 的不规则范围读取虽有 1.05350×，不能弥补规则读取约 23% 的吞吐退化。其不规则 upsert A/A P99 1.213125× 超门，未执行该 A/B。正确编码测试通过并不意味着性能值得采用。

TopK 精确零以已经采用概率复用的版本为对照，不能把这里 7.934660× 与另一 panel 的 27.589788× 相乘当成一次实测。普通 KV GET 吞吐 0.98253×、P99 **1.159396×**，尾延迟越过预声明边界；因此没有获得全部 Native 格无退化结论。small/decay=1 吞吐约 0.97366× / 0.97106× 也保留。

## 提交选择与正确性证据

| 独立产品改动 | 提交 | 首轮状态 |
|---|---|---|
| TopK 复用未变化概率 | `6f3e7a0807aafeb78c6c3f14b57a4218d0695649` | Native 值得后续验证 |
| TWA 流式积分 | `5f4e63e692ee553e4019dde6493ab9e94262e5cc` | Native 值得后续验证 |
| Gorilla word I/O | `c7f2beee91768bf0b73d5db8ad3ca2fc528ab753` | 实测否定，保留反例 |
| 精确编码容量 | `8c10ea01c39e34a34d4f0cc6b14e63a73745cc7b` | Native 值得后续验证 |
| TopK 精确零推进 | `f3e3b70319a869f8763db7b6e26d01359a9a8bbc` | 保留尾延迟反面；格式收尾 `6c0aa34c` |
| HLL 已缓存计数 | `e87f0f643264cc73960f729c7283587175644a1e` | 缓存命中收益确立，写入风险未闭合 |
| Native TS 协议 | 分支 `research/pr158-session-g-native-ts-20261211` | 协议正确性与真实互操作单独验证 |

**算法组合分支含已否定的 Gorilla 提交，A 必须逐项挑选，不能整条合入。** TopK 精确零依赖概率复用；HLL 为单独 3207 子提交。Native 协议的 F save-current 继承提交与 A 已接收的 F 原提交不要重复叠加。

`correctness/` 保存实际 CI 原始日志的 gzip 与精确 SHA。6c0aa34 的 run 48756580911 success，18 个不同新增测试在 core+persistence 与 workspace/all-features 各执行，不能说成 36 个不同测试。HLL e87 的 run 48758999021 success，14 条执行分属 no-default 4、persistence 5、workspace 5。两者默认 ThinLTO 故障门通过，push 跳过的 optimized/platform job 不计通过。

Native 协议 c7b15a78 的 run 48764415406 success，已执行 private codec/ACL/DB/绝对截止时刻、COUNT 对齐、真实 RESP2/3 fanout 和能力关闭门。后续 29053681 的新 Lua 探针发生测试断言错误：私有命令被 catalog 更早正确拒绝，原断言却预期后续 CONTEXT guard。生产边界未放宽；6d3a294a 先证明 EVAL_RO PING 可用，再断言正确的 Unknown Redis command。290 的 release 已通过，新持久化 TCP 开放桶恢复仍以 6d 的实际 CI 为准，不能借用旧 c7 结果。

## 未执行与反例边界

TopK full 首轮因 control smoke 中 1 次约 63 µs 的 TCP KV SET 采样得到 CPU=0，摘要错误地作除法而停止。候选没被构建；不能记为候选失败或候选性能。后续仅将未知 CPU 比率保留为空并禁止未知性能进入 A/A 通过，原两个有效回复、原 traceback 与回放均保留。

Native 旧节点互操作首轮 48772482798 在启动器 maxclients 配置处停止。它不在以上四个首轮算法 ZIP 中，完整原 ZIP/日志/收据已随协议研究分支 b0f8dcf7 保存；三个构建完成、首条互操作失败、0 性能样本。新 run 48776681734 只继续未完成研究，不把失败前完成构建当作协议/性能通过。

架构、各结构算法约束、未采用草稿与主源见 [architecture.md](architecture.md)。本轮没有替换统一 Native 存储、改变 WAL/ACK 强度、降低概率精度、跳过 RNG 序列或把维护工作移出计时来换取数字。
