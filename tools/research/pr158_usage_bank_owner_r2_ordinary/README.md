# Usage Bank-owner R2：前瞻普通 48 项门禁源码

本包复用实际已通过的 R1 ordinary helper `ab004b84a1863d3850378f45705ccd1865cb6ef6`，包括其 Rustc Running 精确目标预筛选修正、fresh target、原 compiler/profile/features、所有者监督与安全上传。**本包尚未编译或执行，不能称为 48 项通过。**

## 源身份与增量

Common 固定 R1 `5c5fc64819cfcbcec74200dd003ffad7c47ffb64` / tree `38702aa0be65922c199dbd90cde61d9212fe6d4c`。Candidate 固定已发布研究源 `2885836d1f424d83d5b5a7922aa1bdfbfb35ba53` / tree `c7cc620ab40e973023e3eaa8f85b0d22f17adb37`，sole parent 为 R1。原始 reference common `7357a5a3ee75c975c0cef8b2f533e512811ccc2c` 只保留为历史参考，不冒称此次增量共同臂。

两 checkout 都取同一个 R1 immutable commit。Common 没有生产或 oracle patch；Candidate 仅应用冻结 `compact.rs` 的 Bank-owner 增量，按原逻辑更新 manifest。完整 index tree 必须精确匹配上述两研究源树，2730 条 source manifest 必须在初始、布局后、测试后实际通过。私有 index 已按同一过程静态重建 Candidate tree。12 个公共测试、所有现有测试正文和完整 CI 均不修改。

R2 只把唯一 Footprint 所有者还给 Bank，保留 R1 的 component/Deadlines 容量维护。没有叠加 Native singleton、Bridge、metadata shell、旧 ledger 或新的生产变化。已停止的异常复现保持停止。

## 真实布局先行：明确改变的规则

这不是纯身份替换。原 helper 解析 15 个正整数布局字段，并要求全部 `candidate <= common`；原规则会对 R2 预期的三个内部尺寸增长阻断。因此，在任何新执行之前冻结如下可证伪规则：

| 私有字段 | R1 common 必须等于 | R2 candidate 必须等于 |
|---|---:|---:|
| width | 56 | 72 |
| short_bank | 48 | 64 |
| wide_bank | 48 | 64 |

两个配置的 R1 数值取自 run `48963805732` 的实际原始 pair 记录，均为上述值；R2 数值仍只是**待验证的精确预期**，不是测量结果。不是允许这三个字段任意增长，也不接受“比预期更小”而自动通过。

其余 **12 项原 `candidate <= common` 约束全部保留**：table、table_align、compact、deadlines、rows_heap、rows_packed、table_lock、shard、store、read_guard、write_guard、exclusive_guard。解析字段 roster、正整数检查、实际打印和完整原始输出均不变。任一外层增长或三个私有值不符合固定预期，均在余下普通测试前失败。

完整 15 项 `growth` 列表仍保存，`no_growth` 仍表示全部 15 项没有增长，预期 R2 必须为 false；不把它改名或伪造 true。另存 `outer_growth/no_outer_growth` 以及实际/预期私有值；verifier 从原始 stdout 重算全部字段与真假状态。最终结果的 `no_absolute_layout_growth` 也保持真实 false。

## 原普通验证合同

每配置依次创建 common/candidate 两个此前不存在的 target，使用 Rust 1.100.0、locked/offline、jobs1、incremental0、O0、debug0、debug assertions 和 overflow checks。保留原 full-core 11 features 与 minus-search-watch 9 features。先各自 fresh 编译并执行唯一的 layout test，**每配置两臂布局全部完成并比较后**，才依序执行其余 11 个 exact test。两个 CI 配置沿用原矩阵安排，合计四次实际 layout；不虚构一个原来不存在的跨 job 全局屏障。

原总数仍为 `12 exact × 2 arms × 2 configs = 48`，其中四次 layout 与 44 次其余普通测试。普通测试覆盖正常插入、覆盖、keep/NX、所有 compact width、容量迁移、正常 TTL 回收、Access 启停、restore、whole-table replace/swap、publication 与历史峰值。物理期望仍来自独立的实际 bucket/Vec/key/Access/value 大小重建，未改成缓存自证。

保留实际 rustc/cargo stdout、全部 Cargo producer 与 fresh 判据、exact Rustc flags/features、源 tree/blob、所有实际测试名/退出码、四个真实 ELF 正文。原 owned helper 和 Cargo JSON parser 字节不变；外层 finally 只在已证实 quiescent 后删除自己的 fresh targets。安全上传在 finally 之后，未证实回收时只上传 supervisor-owned execution.json，不枚举 child 输出。

Verifier 不导入 runner，重读原始编译、测试与布局 stdout，流式读取四个真实 ELF，并独立核对同配置两臂的 compiler/dependency/feature 合同。任何编译失败、缺输出、错误值、非零退出、超时、异常结束或未回收 owner 都不算通过。没有新增 fault、异常退出或 mutation-control 用例。

## 范围和保留的负项

本次是 R1→R2 的普通正确性子集，不是完整正确性或正常 O3 性能验收。原7357参考、R1全部普通/百万驻留负项、受干扰的原驻留轮次、Growth normal 产物审计与尚未执行的 GROW/CHURN 结果均按原身份保留。既有异常路径只保留防御性静态审查与缺少执行证据的限制；不触发或重做已停止项目。

正常 full-service O3、原四表面378、resident54、独立增长/churn以及多读写争用仍是后续单独实验。这里没有产品性能进程、没有 PR 更新、没有 merge。准备动作只冻结 source payload/private tree，须主控读完源码后决定发布 CI。
