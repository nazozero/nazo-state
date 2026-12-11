# 会话 E → A：Search FLAT 余弦候选的源码与契约交接

状态快照：2026-12-11 22:54:38（Asia/Shanghai，UTC+08:00）。本注供集成评审和提交选择，不代表采纳决定或帕累托最优证明。只汇总既有源码审计、实际 CI 和已完成研究；未新增构建、实验或数值重跑。**8aa 的单节点性能保持 pending，待 root 补入最终独立审计。**

## 1. 精确依赖顺序

| 提交 | 精确父提交 | 产品树 | 内容 |
| --- | --- | --- | --- |
| [1395340ae7d4c9235f27a489a42c68c9feec4766](https://github.com/nazozero/nazo-state/commit/1395340ae7d4c9235f27a489a42c68c9feec4766) | `3207c15d75d926846fde6d3e368d4de81a4dca3d` | `1560c8fd012ad41a0f1f6000dc2d154400af66f4` | 已有 FLAT 候选借用及结果前缀选择基线 |
| [5699fc94e7710cb2545d1ae94d2f4383583ff3f3](https://github.com/nazozero/nazo-state/commit/5699fc94e7710cb2545d1ae94d2f4383583ff3f3) | `1395340ae7d4c9235f27a489a42c68c9feec4766` | `d05e67f35b9c7b5ce5c1282b85b9b94fae2ecf79` | 首个有效 FLAT 点触发，缓存有限正查询范数 |
| [8aa3052c902ba23257fcc59b21bb217742c8c6cc](https://github.com/nazozero/nazo-state/commit/8aa3052c902ba23257fcc59b21bb217742c8c6cc) | `5699fc94e7710cb2545d1ae94d2f4383583ff3f3` | `5da5ff82ad607e01e3f4b5200bdfd93af3a2825f` | 复用已解码查询 Vec，原地准备归一化坐标 |

A 应先确认集成树中已有 1395 的语义等价基线；选择评估时保留 **1395 → 5699 → 8aa** 顺序。5699 可以独立评审；8aa 是其增量，不能当作与 1395 无关的补丁。两组实验的对照不同，不能相加/相乘后声称测得 1395→8aa 的总效果。候选的运行时代码只改 `src/native/search.rs`，其余差异是专项测试、研究说明与源清单。集成冲突应围绕当前 `SearchIndex` FLAT 执行分支及 helper 检查，不移入研究 workflow/harness；历史 CI 仅绑定上表冻结树，不能代替最终集成树验证。

源码：[5699 与基线的差异](https://github.com/nazozero/nazo-state/compare/1395340ae7d4c9235f27a489a42c68c9feec4766...5699fc94e7710cb2545d1ae94d2f4383583ff3f3)、[8aa 增量](https://github.com/nazozero/nazo-state/compare/5699fc94e7710cb2545d1ae94d2f4383583ff3f3...8aa3052c902ba23257fcc59b21bb217742c8c6cc)。

## 2. 执行、算术和状态契约

令 D 为维数、M 为实际进入 FLAT 距离计算的向量点数（JSON 多点逐点计数）。两者均不改变 O(MD) 总阶数。

| 项目 | 5699 标量范数 | 8aa 原地坐标 |
| --- | --- | --- |
| 省去的重复工作 | 有限正查询范数由 M 次降为 1 次；查询分量除法仍逐点进行 | 在此基础上，查询分量除法及 half/bfloat 舍入由 M×D 次降为 D 次 |
| 单查询状态 | `Option<QueryNorm>`，含 Legacy/F32 范数/F64 范数 | `Option<QueryNormalization>`，含 Legacy/F32/F64 标签，无范数载荷 |
| 堆分配 | 不增加查询缓存分配；保留原有解码 Vec | 同一解码 Vec 移入 FLAT 分支并可变借用；不 clone、reserve 或增加第二个 D 长缓冲区 |
| 首个点代价 | 计算并保存范数，另有 helper/状态分支 | 另有一次 O(D) 写入遍历；M=1 不减少查询分量除法次数 |
| M=0 | 不准备范数 | 不准备坐标；原有查询 blob 校验与解码仍发生 |
| 非有限/非正查询范数 | 缓存 Legacy；后续继续调用原距离函数 | 检测在任何写入前完成，原查询 bits 完整保留后进入 Legacy |

`Metric::distance` 原函数保持字节不变，继续服务图路径、L2/IP 与异常查询回退。Float32 的范数仍先用 f64 有序平方和及 sqrt，再转 f32；Float16/BFloat16/Int8/Uint8 沿原 f32 范数路径。非 F64 查询分量仍先做 f32 除法，再经原 `normalized` 舍入；8aa 将该 f32 结果精确提升到 f64 保存，点积时转回 f32。F64 沿原 f64 除法。行范数、行分量归一化、乘法和有序求和、最后 `1 - sum` 的类型/顺序保留；未引入显式 SIMD、fastmath、数学重结合、unsafe 或共享缓存。参见 [距离实现](https://github.com/nazozero/nazo-state/blob/8aa3052c902ba23257fcc59b21bb217742c8c6cc/src/native/search.rs)。

必须保留的异常边界：

- 全零/全负零查询、平方和下溢为零、范数溢出为 Inf、含 Inf/NaN 的查询均进入 Legacy；候选会额外做一次 O(D) 资格检查，然后原距离函数仍逐点计算。异常查询没有“免费优化”。
- **查询范数有限正而行范数为零/Inf/NaN 时，8aa 继续使用已准备坐标计算。不能把已归一化查询交回原 `Metric::distance`，否则会再次归一化。** 首行零范数后接有限、Inf、NaN 和再有限行的测试覆盖该状态。
- JSON 文档最小点、`total_cmp`（包括非有限距离）、sequence/key 平局、过滤、半径、前缀选择及分页不变。查询准备仅发生在过滤后真正提供点的 FLAT 路径。
- blob 校验优先级、预算计费和既有文档/点 deadline 检查位置与间隔不变。执行变快仍可能改变墙钟 deadline 是否到达；没有承诺相同超时发生率。

## 3. 未修改的系统边界

没有更改存储表示、统一原生后端、WAL/恢复格式、持久化提交、索引更新/删除/刷新逻辑、锁与并发发布机制、共享索引状态或网络协议。新状态仅属于当前查询。图分支及 `graph.rs`、继承的 selection 测试保持原样；L2/IP 仍直接调用原距离函数，不准备或改写查询，但新增 helper 分派可能有代码生成成本，不能称为性能零开销。跨节点仍由各节点执行原有查询/路由，没有共享或分布式查询缓存。这些是差异范围结论，不是新增并发或持久化压力测试结论。

## 4. 实际正确性凭据与 CI profile 修正

| 冻结源码 | 普通 CI | 专门 O3 语义 job |
| --- | --- | --- |
| 5699 | [48789349167](https://github.com/nazozero/nazo-state/actions/runs/48789349167) 成功；实际 5 cosine + 5 selection 测试在 O0 | [150018714183](https://github.com/nazozero/nazo-state/actions/runs/48795292195/job/150018714183)：59 个 Search 测试全部通过，含精确 10 项 |
| 8aa | [48799029890](https://github.com/nazozero/nazo-state/actions/runs/48799029890) 成功；实际 6 cosine + 5 selection 测试在 O0 | [150042260123](https://github.com/nazozero/nazo-state/actions/runs/48802012398/job/150042260123)：60 个 Search 测试全部通过，含精确 11 项 |

普通 `release-correctness` 实际为仓库 ThinLTO release 加 **`profile.release.package.nazo-state-server.codegen-units=128`** 覆盖，并非完全默认 CGU1；`optimized-correctness`/`native-service` 为 skipped，不能充作已执行证据。专门语义 job 则从实际 rustc/Cargo/执行路径独立确认 O3、LTO off、debug0、CGU128、test=true、八个 core 特性；均有 175 个非 Search 测试被过滤，未算入通过数。测试 ELF 未随 artifact 保留，已核验编译产物与执行路径绑定，未声称离线重哈希缺失 ELF。见 [已发布 profile 修正](https://github.com/nazozero/nazo-state/blob/a393b01c49148f021f5eda6f3bb38b128afabb74/research/pr158-session-e-20261211/normal-ci-profile-clarification.json)。

[专项测试](https://github.com/nazozero/nazo-state/blob/8aa3052c902ba23257fcc59b21bb217742c8c6cc/src/native/search/cosine_query_tests.rs) 以未改原距离函数作 `to_bits` oracle，覆盖六种精度、signed zero、subnormal、范数下溢/溢出、Inf/NaN、较大维数、Hash/JSON 多点、更新/再插入、完整结果及空路径。8aa 另验证指针/len/capacity 不变、仅准备一次、异常查询 bits 不改。样本与 O3 实测不是所有输入、编译器或平台的穷尽证明。

## 5. 1395→5699 的性能边界与全部对照

[单节点 job 150020518584](https://github.com/nazozero/nazo-state/actions/runs/48795292195/job/150020518584) 已完整独立审计：22 cell，AA4/AB4×5 秒，88 预检观测、352 计时窗口；所有 AA 固定门槛通过。12 个常规有限余弦 Hash/JSON×d16/d256×直接 Search/embedded/TCP cell 的四个 AB 配对均提高吞吐并降低 CPU，吞吐中位比值 1.197549–1.755585，主要进程 CPU/op 为 0.569600–0.828465。JSON d256 TCP 的 RSS/PSS 为 **1.013202/1.015526**，阻止“所有内存指标均改善”的结论。内存是快照，不是峰值。

下表均为 candidate/baseline，保留全部 10 个边界/负向对照；末列为四个配对中吞吐改善、主要 CPU 改善的个数。CPU 是直接/embedded 引擎所在进程或 TCP server；合计 CPU 加上 TCP client。完整窗口数与各对照绝对值见本批 `cosine-scalar-completed-v1/reviews/scalar-independent-review.json`，CSV 为 `all-case-metrics.csv`。

| 对照 | 吞吐 | CPU/op | 合计 CPU/op | 样本 P99 | PSS | 改善配对：吞吐、CPU |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| cosine-singleton-native | 1.300039 | 0.770751 | 0.770751 | 0.701738 | 1.000053 | 4/4、4/4 |
| cosine-empty-native | 1.088941 | 0.918368 | 0.918368 | 0.957112 | 0.988175 | 4/4、4/4 |
| control-l2-native | 1.004352 | 0.995730 | 0.995730 | 1.006367 | 0.982297 | 3/4、3/4 |
| control-ip-native | 1.004272 | 0.995781 | 0.995781 | 1.003145 | 0.983719 | 2/4、2/4 |
| control-update-native | 1.089382 | 0.918032 | 0.918032 | 0.942486 | 0.988296 | 4/4、4/4 |
| plain-kv-native | 1.004350 | 0.994677 | 0.994677 | 0.968911 | 1.014110 | 3/4、3/4 |
| plain-kv-embedded | 0.987036 | 1.012234 | 1.012234 | 1.059281 | 0.985425 | 1/4、1/4 |
| plain-kv-tcp | 1.000722 | 0.992699 | 0.986637 | 1.002881 | 1.004807 | 2/4、3/4 |
| cosine-zero-singleton-native | 1.013291 | 0.987161 | 0.987161 | 1.013027 | 0.962392 | 2/4、2/4 |
| cosine-zero-many-native | 0.997771 | 1.002623 | 1.002623 | 1.021755 | 0.980135 | 0/4、0/4 |

singleton +30.00%、empty +8.89% 无法仅用减少重复范数解释：单点本来只计算一次范数，空集不准备范数。代码生成/布局及观测波动尚未分离。embedded KV 的吞吐、CPU、P99 反向值必须保留。update 单位包含模型构造、源检查和查询验证，不能解读为纯写入吞吐。没有 trim、AA 偏差扣除、重试或自动采纳结论。

恰有以下 **7 个 AB cell** 未满足“每个窗口 ≥10,000 次”的预先固定 P99 解释门槛；不得从其较低样本 P99 推断稳定尾延迟改善。其余 cell 跨过样本门槛也不等于获得统计置信保证。

| 低样本 cell | baseline 每窗口次数范围 | candidate 每窗口次数范围 |
| --- | ---: | ---: |
| cosine-hash-d256-native | 4936–4944 | 8464–8496 |
| cosine-hash-d256-embedded | 4816–4824 | 7720–7768 |
| cosine-hash-d256-tcp | 4600–4616 | 7200–7296 |
| cosine-json-d256-native | 3360–3368 | 5896–5912 |
| cosine-json-d256-embedded | 3288–3304 | 5416–5432 |
| cosine-json-d256-tcp | 3192–3208 | 5136–5152 |
| cosine-zero-many-native | 4944–4952 | 4928–4944 |

独立的 [标量跨节点性能 job 150020518536](https://github.com/nazozero/nazo-state/actions/runs/48795292195/job/150020518536) 已被原 AA 门槛拒绝：d256 吞吐 1.086390、服务器 CPU 1.059528、合计 CPU 1.059417 超限，**AB=0**，不救取 d16 子面板、不重试。单节点研究另有 64 个真实三主节点 RESP2/RESP3 完整响应正确性观察通过独立模型，不能替代跨节点性能。已有 [标量语义与 AA 反例证据](https://github.com/nazozero/nazo-state/tree/a393b01c49148f021f5eda6f3bb38b128afabb74/research/pr158-session-e-20261211/cosine-scalar-partial-v1)。

**8aa 单节点性能：pending。** 新增候选的唯一对照是 5699，研究 run 为 [48802012398](https://github.com/nazozero/nazo-state/actions/runs/48802012398)，root 将另行补入其最终审计；本注不借用标量收益作为 8aa 性能凭据。这里的“native”是直接 Search API，不是独立 native Vector；不得外推至图算法、其他精度性能、高并发、持久化重启或跨节点吞吐。
