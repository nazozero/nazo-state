# 工作稿静态章节独立审查

## 范围与结论

被审稿为 `REPORT.zh_CN.md`，SHA-256：

`0c9a2003ec8a047b08eff37f54ccb21f6c6c2bfd6ba4b0ddef2537a3527bd3e1`

**已填写静态章节没有发现数值错误；有两处需要收窄的范围表述。** 本记录不批准尚未填写的 §4 正常对照结果、§5 调度实测解释或 §8 最终交付，也不提前判断 C2 采用结论。最终数据章节完成后仍需整篇声明审查。

本审查者没有撰写报告正文；曾撰写 Kevy 源码对照、allocation census、CI profile 独立审查及 C1 gap 审计。这里是内部独立报告审查，不是外部认证。此次只在 CPU0 读取小型源码、收据、原有 CSV 和报告，没有构建、运行测试、benchmark 或新 profile，没有展开新的大型性能归档，也没有修改被审正文。

## 仅需的两处修正

### S1 — census 的实现与计数窗口应在正文内显式写明

原稿 §5 第 116–122 行数字全部正确，但“scalar 两键覆盖/新插入”没有就地说明新插入的无增长条件，也没有明确该独立 allocator census 的 candidate 是 **C1**。建议将开头收窄为：

> 独立 allocation census 比较完整 F7 与 C1。它在预留容量内、不触发表增长的单线程条件下，只对一次完整公开操作启用分配计数；值构造位于 callback 内，操作引发的旧值析构也计入，而最终 Store Drop 和所有权核验位于该分配计数窗外。144 行的三次重复计数一致，342 个正式原生 owner 最终各析构一次，LIVE 为零。

然后保留现有分配数字。此限定不能省略为一般“新插入只需一次分配”：达到容量上限时 table growth 是额外真实工作。当前收据的 candidate `src/store.rs` SHA 为 `df582df8ad5d5e9d7067ce7f709736d3406cef93131e7239bc74002b01f9613b`，不是 C2 reverse 或 F8 的新执行身份。源上的解锁顺序变化没有被这里重新运行 allocator census。

证据：[census 方法](../census/README.md)、[原始计数](../census/results.csv)、[census 回执](../census/RECEIPT.json)。实际 scenario 名为 `all_new_pair_without_growth`。

### S2 — clock 分解中的一个顶层样本不能细化为 preload

原稿 §5 第 154–155 行的 `149 + 135 + 10 + 1 = 295` 正确；最后一项“**预装载 1**”应改为“**顶层 execute/setup 路径 1**”。

原栈最近的非内联 owner 是顶层 `execute`。这个函数既有初始化/backend 构造，也有创建运行目录所用的 `SystemTime::now()`；保存的样本和本次可用的 ELF 证据没有把这一个计时点进一步定位为预装载。原独立复核因此只将它写作 `setup/execute`，原 CPU 报告的表述也是 `Preload/setup` / `Top-level execution path`。该修改不改变样本数与比例，只避免比证据更细的归因。

证据：[CI profile 独立审查](CI_PROFILE_INDEPENDENT_REVIEW.md)、[原 CPU 分析](CI_PROFILE_REVIEW.md)、固定 CI merge `26551afca0d4469de5e26daff9cd1bd662ca62d1` 的 `benchmarks/src/main.rs` 中 `execute`。

## 已通过的静态声明

| 声明 | 核对结论及边界 |
|---|---|
| F7/P7/Q7 来源和 P7 rejected Drop 保留 | 固定 SHA、两个 `insert_if_absent` 方法与既有身份一致。没有把错误路径整体改称锁外析构。 |
| C1 17+/10−、C2 增量 6+/1−、F7 combined 23+/11− | 与保留的生产 patch 对应；C2 只处理 all-Keep 与成功发布后的正常出口。 |
| 逆序释放删除同一前驱的低锁→高锁再次等待窗口 | 作为静态窗口命题成立；正文保留点写者、部分重叠、Err/panic 反例和未覆盖范围，没有声称测到第二次 park/wake 数量。 |
| 21 条件/282 原计划；C2 8 条件/144 | 与固定计划一致；同 ELF 的 C1/F7、C2/C1、C2/F7 直接同轮比值分别定义，没有要求乘中位数。 |
| CPU0 协调与 CPU1–8 workers | 对本地正常多 worker harness 的源码与已审计 affinity 成立；没有转写为物理多核独占证明。 |
| 正常尾分位与采样诊断分开 | nearest-rank、每角色 100,000 观测才给正式 P99.9、空角色不填零；独立 throughput pass、有限固定工作失去后段并发均已披露。 |
| 生命周期与内存计数 | 正常生命周期的代码窗含构造/预装载/线程预热/完成工作/join/验证/drain/Store Drop 调用；fixtures 和最终分布归并/输出在外。RSS/PSS 仍包含 fixtures、延迟数组和 allocator 保留。§6 另保留 Kevy detached final reclamation 边界，未宣称全部生命周期等价。 |
| 34 phases、16 scheduler 的观测含义 | pre/post 未被改名为纯锁等待；top64 为同操作联合样本；不同边际 P99 不相加；schedstat 的累计 worker-time、零值、边界开销和缺少 worker/op join 均有正确限制。待结果章节仍须保留两个 ELF 的 candidate 含义不同这一既有框架。 |
| 原未协调段与 I/O 缺口 | 000–163 为 164 成功记录；164 只知已尝试、engine status unknown，未补跑；165–281 才接续。原段 nonexclusive / no causal adoption 不因后段持锁或归档恢复而改变。 |
| 前缀保全数字 | 保留的恢复说明/收据一致：164 stdout、328 频次分布、9,309,664 精确 bins、6,400,020 B compact 前缀，以及原损坏 gzip 的逐字节重建证明。该过程没有把研究补成完整成功。 |
| census 144/342 与全部引用数字 | 重新读取 144 条原 CSV，48 个条件各 3 次完全一致；342 created = 342 dropped，所有 final live=0，全部 realloc=0。主文引用的 scalar/Vec64/inline4096/真实删除/Keep/点读数值逐一相符。 |
| CI 7,006/88/22 和 merge 身份 | 与独立复核及保留原件一致；六组均是点 read/write/churn，不能提供退休事务 A/B 收益。采样 checkout 没有被写成 PR head。 |
| 哈希 20.00%、malloc+cfree 22.98% | 为原 exclusive report 显示百分比之和，未用原样本计数分母强行替换。未称为全部哈希成本或可直接删除的总 CPU 百分比。 |
| byte 构造与 native callback 的区别 | 主文明确 byte adapter 在 insert 前构造、返回后释放旧值；native update/transaction 在各自 callback 内构造新 V。没有将 byte 路径的锁外构造位置泛化给 native。 |
| 295/1,188 与 279/1,083、97 子集 | 计数正确；97 不与 279 相加，25.76% ancestry 频率未被说成可实现 speedup。295 的末项细分按 S2 收窄。 |
| TTL live 返回 93.35% / 46.43% | 固定 payload 每次 live 返回贡献 304，原 checksum 整除；分母和四舍五入正确。主文未当作精确 expiry 原因计数，并保留 GETDEL/SET 之间交错与轨迹不等价。 |
| Kevy 完整公开读取/SET 与分区映射 | `get_with` 借用、双方 SET 的实际 payload 复制、不同哈希/shard 冲突图、native/durable/transaction 合同差别均没有被省略。 |
| Kevy 内存 TTL frame 的后续研究边界 | 源码证实 frame 在后续 AOF 检查前构造；正文保留真正消费者及 index/通知/blocker/eviction/demotion 副作用，不提交未经验证的上游 patch。 |
| F8 迁移与验证 | `cb6b8169…` 为此次固定接收端；capacity/is_empty 只给路径语义关系，不给相同文件/ELF或性能身份。F8 正反向 patch 核验与 61 普通+2 doc、4 定向 release、fmt/strict Clippy 均对应独立 gate，未称为 F8 性能矩阵。 |

## 数值与执行身份索引

本次轻读重新核对的 census 值为：

| F7 → C1，单次公开调用 | allocations | requested bytes |
|---|---:|---:|
| scalar overwrite / 无增长 all-new pair | 3 → 1 | 128 → 32 |
| Vec64 overwrite | 5 → 3 | 352 → 160 |
| inline4096 overwrite | 3 → 1 | 16,512 → 32 |
| scalar actual all-delete pair | 3 → 2 | 128 → 112 |
| read-pair Keep | 1 → 1 | 32 → 32 |
| point read / update Keep | 0 → 0 | 0 → 0 |

Census 原 CSV SHA-256 为 `cfd5082674547edd6bb0a152507aa12c17af58258391467c9d548cf8733a78e4`。CI 原 ZIP 为 `bc432035ac0f4b3dc002e3e4e7082e0ce32721b743fc44b674a566b3315a196b`，此前已经完整独立复算，本次复用其 source-bound 审计并检查正文转述，没有重跑 profile。

F8 gate 回执 SHA-256 为 `f2cce2b7b1e7237e86a1f5b45862486443f86c20c394e06c7819f5063ec2dba4`。C1 gap audit 为 `efa877c5099d5fd57808bf0eb21b087d88301d2d5e1251f3330c2869a4fd732c`。这两份证据各自的作用域没有互换。

工作稿最上方仍是进行中状态；完成最终正文时应按实际收尾状态更新。这是待收尾项，不是本次从未填写结果中挑选结论的理由。除 S1/S2 外，本轮未要求改变已填写静态章节，也未要求任何额外测量。

## 两处修正的后续确认

协调者随后采纳 S1/S2。本审查者再次只读核对这两个段落：`REPORT.zh_CN.md` 当时 SHA-256 为 `586e85e2ff3ece811d5b436bcc3762564e8c1b52b95ba32c767dd93925c3f773`，已经明确 F7 vs C1、单次公开操作、预留容量无增长、final Drop 在分配计数窗外，以及顶层 execute/setup ancestry 的定位限制。此确认仅关闭 S1/S2，仍不覆盖未填写的正常/调度/最终结论。

经协调者授权，`CI_PROFILE_REVIEW.md` 原表中的同一条 `Preload/setup` 也收窄为 `Top-level execute ancestry`，并补充不能定位到具体调用点的说明。相关独立审查表同步使用这一准确名称，其他统计、原 ZIP、原分析 JSON 与 checker 代码不改。原 checker 在公共锁内重新读取原 ZIP，所有 7,006 原样本、88 行、22 个源码检查再次通过；新旧 checker 输出只差 `reviewed_report_sha256`，数值与源码检查对象完全相同。旧检查回执、可正反向逐字节还原的解释 diff 与前后 SHA 保留于 [说明修订记录](ci-profile/revisions/execute-ancestry-20261129/REVISION.json)。没有新增 profile 或 benchmark。
