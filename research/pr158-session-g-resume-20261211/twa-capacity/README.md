# G 续接：TWA 与编码容量的完整服务研究收口

本次只对已有结果离线复核，没有重跑构建、服务或性能负载。冻结基线为 `3207c15d75d926846fde6d3e368d4de81a4dca3d`；完整服务研究 head 为 `9200740bb0ca24f23b8b12785895952c17dc5edb`，run [48772292795](https://github.com/nazozero/nazo-state/actions/runs/48772292795)。TWA 仅叠加 `5f4e63e` 的 aggregate 文件差异，容量仅叠加 `8c10ea01` 的两个容量文件差异，没有包含其祖先中已否决的 Gorilla 改动。两项暂不作为满足全部验收条件的生产成果。

## 可继承的实际结果

| 项目 | TWA | 编码容量 |
|---|---:|---:|
| Artifact ID | 16520313211 | 16520353985 |
| 原 ZIP 大小 B | 5,930,638 | 5,224,654 |
| 原 SHA256 | c54cc65c9d8e6ba8134a735078f2ba4b59a97404961c2e589fbe0c5545d3cc38 | 3a0c7d54ee7e595194650fa1195e808dc9f23c1ceaf9b727d1786f486a26ec34 |
| 已执行 A/A 格 | 30 | 30 |
| 已执行 A/B 格 | 30 | 23 |
| A/A 不通过、未执行 A/B | 0 | 7 |
| 全量原始行与逐行直方图 | 528 | 472 |
| 逐测量持久化重开 | 192：baseline 144 / candidate 48 | 152：baseline 124 / candidate 28 |
| 独立非计时 ACK 重开控制 | 12 | 12 |
| 原始算术、来源、门与直方图复核 | 15,532 项 | 13,874 项 |
| 额外 source-v1 WAL/采样容量核对 | 1,584 项 | 1,416 项 |

合计 32,406 项检查通过。原始 ZIP 仍以 CI artifact 为来源，不重新上传或归档。`twa-capacity-closeout.json` 保留全部已执行 A/B 的逐对比率及绝对中位数、全部未执行格及来源/覆盖边界；完整中间复算留在本执行环境的 `*.full-review.json`。

## TWA：执行路径收益存在，内存反面未闭合

以下比率均为候选/对照、四对逐对比率的中位数，不混合两个 runner。

| Memory TWA 吞吐 | Native | EmbeddedCommands | TCP |
|---|---:|---:|---:|
| regular | 1.55760× | 1.20394× | 1.19429× |
| irregular | 1.34804× | 1.18554× | 1.12171× |
| trailing NaN | 1.14630× | 1.11141× | 1.06903× |

30 个有效 A/B 格的吞吐、CPU、P99 均未越预先声明的回退阈值。仍有三个 EmbeddedCommands / Memory 格的内存超界，包含普通 KV 对照，不能声称未使用 TimeSeries 时没有额外成本：

| 场景 | RSS 配对中位比 | PSS 配对中位比 | PSS 两臂绝对中位 KiB |
|---|---:|---:|---:|
| KV SET | 1.05003× | 1.05678× | 9,120.5 → 9,622.0 |
| TWA irregular | 1.04567× | 1.05215× | 11,106.0 → 11,774.0 |
| TWA trailing NaN | 1.05404× | 1.06211× | 11,168.0 → 11,821.5 |

这些是实际进程观测，不能仅凭删除临时 Vec 的源码推断为内存改善，也不能未经证据归因为布局或噪声。TWA 算法的功能/位序/聚合计算顺序验收继承原 CI；当前剩余问题是这三个内存反面的原因与可接受性。

## 编码容量：追加收益与普通 KV 内存反面同时保留

Memory 不规则追加吞吐：Native **1.11558×**、EmbeddedCommands **1.07107×**；对应 CPU **0.896399× / 0.934905×**、P99 **0.880529× / 0.838601×**。TCP 的追加格 A/A 内存门不稳，未执行 A/B，不能从 Native 或 Commands 外推。

Native / Memory 的普通 KV GET 与 SET PSS 四对均上升：

| 场景 | PSS 比率 | PSS 两臂绝对中位 KiB | 四对 PSS 比率 |
|---|---:|---:|---|
| KV GET | 1.07213× | 3,618.0 → 3,855.0 | 1.06395, 1.05452, 1.08030, 1.08532 |
| KV SET | 1.07010× | 3,654.5 → 3,908.0 | 1.07794, 1.06226, 1.05906, 1.08235 |

全部七个 A/A 失效格继续保留为未决：Native Sync upsert 与 KV SET（P99）；Commands Sync upsert（P99）与 KV SET（CPU）；TCP Memory KV GET 与 irregular append（RSS/PSS）；TCP Sync KV SET（吞吐）。其余 23 个已执行格的吞吐/CPU/P99 未越声明门。Commands Memory regular range 吞吐仅 **0.95757×**，虽在阈值内也不得从汇总中删除。

## 集成与下一步边界

本轮实际核对 A 组合 `142825b2eab5ddd915ba2399048bacc0a96404ae` 的 `src/native/timeseries/aggregate.rs`、`src/native/timeseries.rs` 与 `src/native/timeseries/context.rs`：三个 blob 均与 `3207c15d` 完全相同，因此 **TWA 与容量均尚未集成**。不得整条合入 `6c0aa34` 算法栈，因为它含已否决的 Gorilla word-I/O。

已有 60 格预声明研究已经完成；不需要再跑一遍全套。继续研究时，应首先关闭 TWA 三格与容量两格的内存问题；容量的七个未决格只在需要完整验收该候选时按独立预声明续测。两项的代码边界分别为单一 aggregate 文件和两个编码容量文件，保持独立交付。

## 复核方法与限制

复用了已发布 `bceb59f2:research/pr158-session-g-results-20261211/review/verify.py` 的来源、特征、原始行、直方图及重开复核。唯一摘要适配是后续实验已经采用的 CPU=0 smoke 修复：所有含未知比率的指标保持 null，不删配对或补零。旧 verifier 的历史非零分母假设在新 smoke 上拒绝；该 reviewer 合同差异保留记录，没有判作产品失败。随后逐行独立核对 source-v1 WAL setup/batch 上界及最大样本预算。完整功能集、Rust 1.100.0、O3/LTO-off/debug0/CGU128 的实际 Cargo target/features/profile/fresh 收据均通过；不能把此性能结果称为默认 ThinLTO 性能。

Artifact 没有 ELF 本体，只能核对 runner 的 ELF hash 与实际行的关联，不能在下载后重哈希不存在的二进制。TCP CPU 仅计服务进程；P99 是批次直方图而非单命令延迟。每格四对、单 VM 串行运行不能排除宿主共用资源。ACK 后进程终止重开不等于物理断电证明。

### 离线重现

从上述两个 artifact 下载原 ZIP，分别命名为 `twa-full.zip` 和 `capacity-full.zip`，保留原始字节。将 `review.py`、`followup_verify.py` 与 `closeout.py` 放在同一目录，执行：

```bash
python3 review.py --evidence-dir /absolute/path/to/original-artifacts
```

脚本仅用 Python 标准库，核对原 ZIP digest 后生成逐行复算报告及小结，不需要编译器、网络或运行服务。
