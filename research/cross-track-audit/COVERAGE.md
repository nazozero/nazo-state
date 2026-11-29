# 冻结研究覆盖与关联任务闭包

**结论：在本次八份固定研究归档及已保存 GitHub 正文/评论中，关联任务闭包完整；没有发现遗漏的新研究 Issue 或 PR。** 已确认原任务 #2、#3、#4、#5、#16、#17、#18、#19，关联 Issues #6、#7、#8、#11、#12、#13、#14，以及 PR #1、#9、#10、#15、#20。这个结论限定于冻结证据，不表示当前 GitHub 或 #19 的最新状态。

机器可读索引：[evidence/linked-task-index.json](evidence/linked-task-index.json)。索引保存全部匹配的来源、行号、上下文、命名空间排除项、输入哈希及逐路线验证层级。

## 1. 八个独立固定入口

| Issue | 固定 Git SHA | 冻结子树 | 文件数 | 直接文本扫描 |
|---|---|---|---:|---:|
| #2 | `176f2823da04b5c55d5f4d38bcc2077657a9303b` | `research/concurrency` | 34 | 34 |
| #3 | `5fc11dd75f7d51daad150d85bee7c238cb87e671` | `research/data-layout` | 55 | 55 |
| #4 | `077272bbb76d34bf13019087d81b9240439d0a9b` | `research/independent-state-model` | 44 | 44 |
| #5 | `9353124e2b9ad346e434d823a42eb5c6b073d64f` | `research/spacetime` | 48 | 48 |
| #16 | `01e9e2854fe21bc0289307db580907ab8b51921b` | `research/round2-math-foundations` | 244 | 226 |
| #17 | `1a39d0574fcad0a918adee4995b790296e4b6292` | `research/math-physics-round2` | 73 | 69 |
| #18 | `ab9326a93272ba72ffbbf5184d9ee17a2ba768be` | `research/number-theory-algebra` | 56 | 56 |
| #19 | `1b5bcdfc0eb781f31b51ea8292c8fd1b339af120` | `research/round2-complexity` | 39 | 39 |

共 **593 份文件**；其中 **571 份**直接以 UTF-8 文本扫描。另在内存中展开 3 个 tar.xz 归档、11 个独立 xz 流和4个 gzip 流，扫描 **155 个文本成员/展开文本**；其中没有新增任务引用。二进制 proof 流不作为文本链接来源，也没有因完成链接扫描就声称完成证明重播。冻结目录未被修改。

现有 GitHub 证据包括 **15 个 Issue 正文、5 个 PR 正文、39 条 Issue 评论、1 条 PR 评论**。正文与评论单独计数；没有通过联网刷新获取新状态。snapshot中的重复HTML正文没有重复算成独立证据。

## 2. 已确认的关联任务

| 关联记录 | 来源关系 | 固定证据入口 |
|---|---|---|
| Issue #6 | #2 派生：borrowed read 与 owned return 的生命周期协调 | #2 `STATUS.md`/`RESULTS.md`；保存的 #6 正文 `Parent: #2` |
| Issue #7 | #2 派生：事务依赖与 durable publication | #2 `STATUS.md`/`RESULTS.md`；保存的 #7 正文和发布/ack差异评论 |
| Issue #8 | #3 派生：origin 信息与 payload 移动；与 #14 相互关联 | #3 `ORIGIN_MOVEMENT.md`、`theory/FINITE_K4.md`；#8 正文 |
| Issue #11 | #5 派生：不重建原生值的 TTL-only renewal | #5 `factorization.md`/`REPORT.md`；#11 正文 |
| Issue #12 | #5 派生：共享 expiration certificate 并发修复 | #5 `REPORT.md`/`STATUS.md`；#12 stale=3/writer=5/cleaner=100反例 |
| Issue #13 | #4 派生：固定元数据下的精确 horizon advance | #4 `RESUME.md`/`HORIZON_LIMIT.md`；#13 正文与后续评论 |
| Issue #14 | #3 派生：同一最终逻辑集合的历史空间放大与有界修复；与 #8 相互关联 | #3 `STATUS.md`/`README.md`；#14 正文 |
| PR #9 | #2 的研究快照 | 冻结 #2 显式链接；保存PR head为 `176f2823...` |
| PR #10 | #5 的研究快照 | 冻结 #5 显式链接；保存PR head为 `9353124e...` |
| PR #15 | #3/#8 的研究快照 | 保存的 #3/#8正文和评论；head为 `5fc11dd7...` |
| PR #20 | #18 的研究快照 | 保存的 #18正文；head为 `ab9326a9...` |
| PR #1 | 已存档的原生引擎基线背景 | 保存PR正文/评论；快照记录 merged=true、head=`a7cfb147...`；不是新增研究路线 |

PR #1 没有被伪造为冻结八路线文本中的直接链接：它由已有基线PR采集记录纳入。保存记录的 `merge_commit_sha` 为 null，因此本索引不据此证明精确的 Git 祖先关系。PR #9/#10/#15/#20 的 draft/unmerged 是保存时的状态，不是当前在线状态。

二轮文本中直接引用第一轮固定 SHA 的位置也进入索引，补足只写研究名称/路径和检查点、未写 `#编号` 的确定关联。所有可确认引用都能解析到已有记录；缺失记录数为零。

### 避免伪关联

- 11处 Linux `#1 SMP` 是内核构建序号，不是 PR #1。
- #19 文献页中的 `(#6-...)` 是本地章节锚点，不是新的 Issue #6证据。
- Erdős #728 是数学问题编号，不是本仓库 Issue。
- #129384 属于 `llvm/llvm-project`；保留为外部技术来源，不纳入本仓库研究任务。

## 3. 科学审查层级与实际执行

链接扫描完整，不等于593份文件均逐字重审，更不等于所有结论已有机器证明。实际证明阅读、源码核查、原始数值复算与原证书复跑分别如下。精确细目见 `encoding/input-manifest.json`、`lifecycle/CLAIM_LEDGER.md`、各独立 verifier receipts 与来源审查账本。

| 路线 | 本轮真正审查/核查 | 独立数值或证书工作 | 明确未做或未证明 |
|---|---|---|---|
| #2 | SC固定标量与split内核、AR IRIW、descriptor/OCC反例、借用与持久化基线 | 336行原始数值的算术/约束复算 | 原quantile只保留摘要，未从样本重建；有限SC模型不是完整Rust弱内存证明 |
| #3 | origin/最后孔/K4完整证明；page及rank关键实现 | 151状态/846请求独立K4检查；1,368行原数值/汇总核查 | 未重跑benchmark；未重新生成全部#3原始trace digest |
| #4 | COVERAGE_MODEL、DEADLINE_MODEL、HORIZON_LIMIT及Covered/collect源码 | 3,036个timed记录独立复算 | 未重新执行硬件实验；账面成本界不冒充物理下界 |
| #5 | model/factorization/cohort/singleton证明、反例和timing范围 | 1,150行独立复算 | 未证明完整共享摘要/目录/事务并发或恢复协议 |
| #16 | 最终rank解析证明、有限闭包模型、S4局部构造、moment/reserve证明、encoder/checker/guard关键源码 | 276部分布局对/576末端对；两份完整正SAT锚点；145 RUP cut/35,161 reason；7份原Rust证书复跑 | 未重建native Varisat完整proof链；timeout/cap仍为no verdict；一般U4未决 |
| #17 | THEORY及repair/phase/fairness/adaptive/transactions/dynamic-directory，tree/inbox与图/lasso相关源码 | 651行含72 smoke；663,564原始latency样本重算 | 未运行原benchmark；不把局部生命周期协议扩大为整个引擎正确性 |
| #18 | interpolation、C7/C8、slot-label span完整证明及关键kernel/harness/summary源码 | 4,948独立Vandermonde状态；29,580变换；84,116系数；4,480原digest重建；2份原Rust证书复跑 | 原型慢不证伪全部代数方向；没有全引擎优势结论 |
| #19 | 仅固定1b5bcdf的MODEL、SPARSE-SEARCH、screen成本/结果/恢复及相关RIR/pending源码 | 36 traces/228行/933,888样本/456 quantile对象/14源码指纹；338,396 basis及同数pending系数；30 Johnson四元组和五cover失败 | 未重跑solver或benchmark，未验证旧H=5 UNSAT；研究仍未完成 |

九份原Rust证书复跑（#16七份、#18两份）与新写独立 checker 分开记录。前者证明同一来源程序在Rust1.100.0/Edition2024下复现了保存输出，不伪称九份独立重写证明。所有新Rust构造也保持该工具链。四条生命周期审查路线共核对30个 measurement-source Git/SHA256身份；#19另核对14个。源码身份、正确性证明和硬件隔离是不同结论。

原型新增的二探针负界、三探针树正构造、有序/双端残差及固定G的mincut解码关系，有各自的新证明和独立有限检查。它们不回填成原八位研究员此前已经得出的成果。

## 4. 2026数学与外部形式证明的审查限度

来源审查保存40个来源/端点与8个获取失败，详见 `sources/SOURCE_PROVENANCE.json`、`sources/MATHEMATICAL_SOURCE_AUDIT.md`。实际包括固定RH `Main.lean`全文与部分`MainInequality`，ETH `Final.lean`端点与ECCC347有限可得文本，379/380适用范围，Hirsch/CM-Hodge选段，BSD专家意见，NS条件端点与YM委员会声明，以及Jin/CMZ26可取得的具体声明；不声称所有论文全文已审。

**没有在本地完整重建大型外部Lean/Mathlib、Comparator或kernel依赖闭包。** 代码blob、论文中的端点、外部验证记录和本地完整编译是不同证据层级。92页晚近CM/BSD预印本尚未审；CMZ26全文获取失败；矩阵指数端点版本范围差异没有被默认为已解决。经典文献只按来源账本声明的原文片段/定理范围引用，不将有限阅读扩成全篇核验。

## 5. 完整性声明与时间边界

**冻结证据中的关联闭包完整；没有遗漏的新任务。** 该声明同时包括现有七个子Issue、五个PR、八个主Issue，及已保存评论内的可确认回链。压缩档案内可读文本也没有新增编号。

这是一项有限语料闭包核对，不是对GitHub今后所有更新的断言，也不包含当前审查新建的#21及后续研究任务。重复历史文档并未全部再次逐字阅读；旧实验未全部重新执行；外部形式证明闭包未完全重建。所有这些限度都作为交付的一部分保留。对#19只读取固定检查点，不访问其活动状态，不修改其Issue/分支，不把恢复中的成果提升为最终结论。
