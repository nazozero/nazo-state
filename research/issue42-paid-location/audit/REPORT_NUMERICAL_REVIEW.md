# 总报告独立数字审查

审查者：`/root/lookup_controls`。报告作者：`/root`。

**未发现主表、所列正文性能数字、单位换算或统计顺序错误。** 本次直接读取
12 份原始 `runs.jsonl`，重新计算报告中的数值；没有运行引擎、benchmark、Rust
编译、trace oracle，也没有调用要求当前工作树等于历史构建源的旧 checker。
报告、历史源码和原始实验数据均未修改。

本审查独立于总报告作者。我曾编写 Box/Arena 的强化 lookup API 和 census
harness，因此这不是对这些自有实现的独立源码认证；相应非作者源码审查已由
其他审查者单独保留。本轮核对的是总报告是否忠实表达原始数据。

## 固定输入与覆盖

被审查文件：`research/issue42-paid-location/REPORT.zh_CN.md`。

SHA-256：`584cec4e2368664c130d1178a9e4c76ead33e0781a62c2e01178e23162bff95f`。

可复算程序：[check_report_numbers.py](check_report_numbers.py)。机器收据：
[report-numerical-checks.json](report-numerical-checks.json)。收据包含报告/checker
hash、12 份原始数据与完成收据 hash、相关范围文件 hash、统计检查数量，以及
生命周期表每个配置的三次完整阶段求和结果。

| 被核主表 | 打印数值数 | 直接重算来源 | 完整范围来源 |
| --- | ---: | --- | --- |
| C2 native，65,536 keys 的七种操作 | 42 | C2 native throughput 原始行 | `c2-native-independent-summary.json` |
| C2 native Baseline/grouped64 尾部 | 42 | C2 native latency 原始行 | 同上 |
| C3 64/256/1024 shards | 24 | C3 native 两个阶段原始行 | `c3-baseline-shards-independent-summary.json` |
| 完整 C2 external16 吞吐矩阵 | 96 | C2 external throughput 原始行 | `c2-external-independent-summary.json` |
| 选定 external 场景 CPU 与尾部 | 60 | C2 external throughput/latency 分别取值 | 同上 |
| C3 Baseline256 external 吞吐 | 16 | C3 external throughput 原始行 | 同上，保留独立 campaign 名 |
| Census MiB 与完整生命周期时间 | 60 | Counted 单次字节、plain 三次阶段数据 | `c2-census-independent-summary.json` |
| **合计** | **340** | **276 个格式化单元格** | **全部匹配** |

此外独立核对了 C1 正文的 **19 个时间/尾部数字**、四种 u64 提示实现的实际宽度，
以及 grouped-256 miss 的 20,698 ns、grouped-64 tx2 的 21,480 ns 两个不利 P99.9
观测。它们确实来自保留的重复记录，不是被替换后的数字。正文 fat-str 40B 属于
已有布局证据的声明，不是本轮 u64 原始硬件行产生的新观测；本审查未新增编译
或将其声称为一次独立运行时测量。

对主表及上述正文涉及的范围，重新计算并核对了 **1,083 项 min/median/max**。
完整范围文件的对应数据均与原始行一致。所有计时配置都保留互异的三个重复；
counted census 取值明确只有一次，没有冒充三个重复的分布。

## 统计口径与单位

- Native 时间重新计算为该次 `elapsed_ns / operations` 后取三个重复的中位数。
  churn、tx2、sparse-expire 继续使用报告声明的完整周期/事务单位，没有除以内部
  子操作数而降低表观成本。
- External 吞吐重新计算为 `successful_operations / elapsed_seconds / 1e6`。
  表中 M 为十进制百万；四 worker 的 completed ops/s 是整个运行的成功操作吞吐，
  没有再次除以 worker 数。
- External CPU 重新计算为吞吐阶段的进程 CPU 秒数乘 `1e9`，除以该次成功操作数。
  它没有使用粗粒度 procfs tick 差、whole-process setup/teardown 时间或另一阶段的
  CPU 值。
- P95/P99/P99.9 各自对三个延迟运行的对应百分位取中位数；没有从吞吐倒数推算，
  也没有把不同重复合并为一个分布。原始逐操作向量缺失，因此本次复核的是报告
  对已存百分位的选择、统计和转写，不是重新构造每次运行的原始分位数。
- Census 的 MiB 严格按 `2^20` 字节换算。增长后 requested/usable 及删空后 retained
  requested 都先扣除**同一进程**无 Store 基线。它们是端点 live bytes，不是区间
  peak、RSS 或按元素大小推断的分配量。
- 生命周期时间严格按每次 plain 运行的构造、首批插入、第二批插入、删除/析构、
  Drop 空 Store **五个付费阶段先求和**，再取三个总和的中位数。排除无 Store
  timer 基线，按 `1e6 ns = 1 ms` 转换。没有把各阶段的中位数相加，也没有混入
  计数版的时间。15 个表内配置全部吻合。

## 总量、恢复与范围核对

12 个新矩阵的原始行数分别为：C1 210+75，C2 native 294+147，C2 external
288+288，C2 census 75+25，C3 native 126+63，C3 external 48+48，总和确为
**1,687**。所有对应完成收据的成功标志、行数与原始 JSONL hash 一致。

25/25 个 counted census 配置在 Drop Store 后 requested 与 usable 活跃字节
均精确回到各自无 Store 基线；报告没有将此解释为 RSS 归零。各 external 行
的 65,536 keys、64B payload、16/256 shards、20,000 warmups 和吞吐/尾部预算
与正文一致。根据去重后的原始 trace 配置计算 94,200,000 个正式模型步骤，
加上既有四个短 smoke 模型的 3,200 步，等于已有独立 oracle 收据记录的
**94,203,200**；本次没有重放它们。

报告使用的原始数值和范围既包括改善，也包括回退和较慢重复。跨 C2/C3 批次
比较、闭环延迟、计数版不能用于速度结论以及硬件准入未完成的限制，在报告
中均有明确说明。本次数字审查没有将这些观测升级为独占硬件或通用引擎胜出
证据。

## 非阻断说明

External 的完整范围确实存在，且本次已直接与原始行核对；报告目前在相关
段落中以“external 独立审查”文字指向它们。建议作者补上
`audit/c2-external-independent-summary.json` / `.csv` 的直接链接，方便读者
定位全部重复。此项是可导航性建议，不是数字错误。

本审查未重新认证 #37 的历史 1,347 行、P/Q/I 文献/issue 状态、所有证明、CI
执行或未归档执行历史；这些属于各自冻结证据的范围。当前旧 lib.rs 纯格式化
变化也没有被用于覆盖或放宽任何历史 source/ELF 审计。本次数值结论仅绑定
上方明确列出的报告字节与机器收据中的原始数据。

## 增量接受：P 最终恢复点元数据

已只审查报告 §2 的后续单段变更，并接受更新后报告 SHA-256：

`d41cf1c3140b50891442387084622e2b2626bdad2dc2b2848253dfb051864b37`。

增量基础仍是上方完成全量数字审查的
`584cec4e2368664c130d1178a9e4c76ead33e0781a62c2e01178e23162bff95f`。
直接比较其已存在的 Git blob 与更新文件，差异恰为 §2 的一行段落替换；全部
Markdown 表格行及 §3 至文末字节完全相同。因此原七张表的 340 个数值、关联
范围与本轮性能正文的审核结论原样继承，没有重新运行全量 checker、trace
replay、编译或 benchmark。原 `report-numerical-checks.json` 保持原始 hash
与审查边界，不覆盖为一次不存在的新全量审核。

已直接读取本地 Git 中 P 的最终提交
`2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9` 下的
`research/local-frontier/REPORT.zh_CN.md` 和 `RESUME.md`：其最终报告/恢复入口
更新没有改变 Inline/R5 数据固定点
`98466791c8bf957151604f7786b564a4ac48e89e` 与实现源
`64a6e84822312dd063ddc85bf4a1267eb6d156f1`。新段落保留两者的区别，未把最终
文档提交冒充原测量源或原始数据提交。

上游最终报告明确分类的 summary 单元格数量也经本次简单加总核对：

- `22,428` 数值 + `3,780` 空值 + `336` 重复次数 = **26,544** 单元格。
- `7,164` 数值 + `1,260` 空值 + `108` 重复次数 = **8,532** 单元格。

新段落将这些总数称为含空值及重复次数的 summary 单元格，未称为全部数值，
与该冻结上游报告一致。本增量审查只确认这些元数据及统计分类的忠实转写，
没有重新认证 P 的测量矩阵，也没有把后发布证据回填为 C1 设计时已知事实。
