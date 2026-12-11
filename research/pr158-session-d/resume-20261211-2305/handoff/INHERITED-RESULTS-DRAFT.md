# 会话 D：继承的有效成果与采用边界

旧实验资料截面：**H=`b2c44a79e1aee7b8143e525c67daad0fbec15564`** 的 `research/pr158-session-d/results-20261211.md`（下称 **S**）及 `bridge-results-20261211.md`（下称 **B**）。只摘录已有实验，不重新分析原包、不追加测试。

数值均为报告中的逐对 candidate/parent 中位比值，**T>1 表示吞吐提高，CPU<1 表示每公开命令 CPU 降低**；不是不同候选之间的绝对比较。**P** 指旧研究实际 Rust 1.100、完整原生功能、O3 / LTO off / debug 0 / CGU128；不等于新按需研究的默认 ThinLTO/debug1/CGU1，也不统称后来版本的 `--all-features`。

| 成果 | 精确测量父 / 候选或已验证 head | 已有处置与关键端到端结果 | 原 profile、证据及反例边界 | 当前 A 底座是否包含 |
| --- | --- | --- | --- | --- |
| 固定 bootstrap 字节码缓存 | 父 `3207c15d75d926846fde6d3e368d4de81a4dca3d` → 候选 `1f3b0a9b364a73c8e0af93e94f136ab02427d8b7` | **EVAL 的有效局部成果；报告记录 A 已接收进入历史组合候选。** Memory EVAL const：Embedded T **1.692355** / CPU **0.590906**；TCP **1.564681 / 0.632992**。S §1–2。 | P；首轮每 case 三对、0.5s/1000，未逐 case 平衡；有明显 AA 波动，不能提升为新严格质量门通过。每 owner 最多64KiB，每次仍 fresh VM/独立GC graph；FCALL loop 有反面，不能称零内存或全局收益。 | **机制存在。** e08的5/8原Rust文件与候选整文件一致，其余3处实例Bootstrap调用链已核；见CURRENT-A-INHERITANCE。仅源码状态，不证明组合收益。 |
| count-only hook 快路径 | 同父 `3207c15d75d926846fde6d3e368d4de81a4dca3d` → `f4bedd2cedeb4b932cc24325eb7142fa1a4f3d0d` | **建议作为 loop 优化进入组合验收；非全局最终接收。** 预注册复验 Memory FCALL loop：Embedded T **1.458282** / CPU **0.685735**；TCP **1.329227 / 0.749457**；两入口均6/6吞吐提高、CPU降低。S §3。 | P；复验六平衡对、1.5s/1000，八格原AA门通过；loop不足每窗10k，不签尾部改善。TCP GET CPU **1.009238**；Embedded native-call P99上升6.26%。192复验窗、9193独审检查不等于置信度；未上传ELF不能称独立字节复核。 | **机制存在。** e08的debug.rs/state.rs整文件与候选一致，当前VM trap调用链已核；不声称当前组合已获同等收益。 |
| compact native metadata | 父 `646642035c36eba606498fa7ecc3f091f1c7af98` → `3275445c947e484031b6cca34f038b63c3541c50` | **可单独审查的目标桥接收益；未证明全局帕累托。** Memory FCALL ACL：Embedded T **1.094988** / CPU **0.913312**；TCP **1.047826 / 0.953881**，均6/6正向。B §1、3、5。 | P；384窗、16格，AA15/16通过；ACL尾部计数达10k。Embedded loop T **0.986255**、CPU **1.013939**且6/6不利；TCP Write GET AA失败，表面收益不可归因。目录未实例化的PSS下降有状态条件，不承诺暖COMMAND后持续收益。 | **该指定Lua桥接改动未包含。** e08的vm/api.rs等同旧父，调用点仍读JSON元数据；不泛指其他Native元数据设施缺失，不重开旧目录研究。 |
| borrowed Lua string arguments | 测量父 `a6fc6a162af3360e3ffa1af51d4d8ab959d6ecf7` → `da4ba03a734aa79ebba27f974d9ea5832514dad0`；补充语义 pair 见下 | **目标原生命令桥接的有效局部成果；可单审，非全面采用证明。** 六个 FCALL native-calls格吞吐提高 **2.222%–3.150%**、CPU降低 **2.299%–4.295%**。Embedded Memory small-bytes：T **1.033156** / CPU **0.967893** / P99 **0.928371**。B §1、4–5。 | P；528窗/22格AA全过，仅8/22格全部窗达10k。最终BudgetBuffer仍计费，保留GC/heap/quota/unwind，无新unsafe/副本存储。TCP Write GET T **0.971645**、CPU **1.048451**、P99 **1.026061**；RSS/PSS双向变化。公开oracle修订和后续7exact不伪装为原性能run执行。 | **该指定runtime/桥接改动未包含。** e08的runtime/lib.rs和vm/api.rs等同旧父，with_bytes及相应测试不存在；旧局部收益不替代当前A组合门。 |
| Lua 编译期可关闭与能力边界 | 精确已验证 head `dcfbaac8f9f18499645a60396aab76def0778aed`。**非父/候选性能配对：S未给出配对父SHA，不能虚填3207或Git直接父作为实验基线。** | **明确的功能模块化成果。** Lua-off三项公共能力测试、unsupported-function-snapshot精确1项实际通过；combined reduced为Embedded3+TCP14次执行。正常依赖树无9项Lua denyset；保留普通原生数据与所有权。S §5。 | 此项不报告提速。all-features Clippy/workspace/default ThinLTO等原门有执行；no-Lua lib仍16警告、libtest12警告，不声称`-D warnings`通过。过滤为0不计通过；debug fault门、跨平台跳过、旧peer协议接合边界不扩大。 | **Lua编译边界已在A源码截面核对存在**：`e08ec3a4984c6d04eddd08bce13f3b87a95b2f20` 的 server Cargo/lib；仅证明所列边界存在，不宣称与dcf整项字节相同或本轮重跑回归。 |

**精确补充及源码证明：** borrowed arguments 后续共同语义父为 `c626b99265f885f7b102d467f12f667b49a18876`、候选 `be045a50ea393e2238c1354da6ae304e84d7167d`；run48778334758实际父/候选public各2项、候选runtime private3项，699独审检查，未重跑性能。A源码截面e08的 `crates/nazo-state-server/Cargo.toml` 明确 `lua=[dep:omnilua,dep:nazo-lua-libraries]`、两依赖optional、omnilua0.7.6关闭默认features且保留coroutine/debug；`src/lib.rs` 具有相应Lua构造/路径cfg。本次只作原生Git有界只读核对，没有新构建。

**汇总使用规则：** 保留这些真实正面成果及原反面，不将五项比例相乘、不混合不同父版/profile，不把历史接收写成当前A已集成，更不把它们替代 c752 新按需研究 `48854468538` 的性能验收。本表是唯一一次旧阶段继承摘要，不触发重研或择优复测。

当前A源码状态的独立定点核对见 [CURRENT-A-INHERITANCE.md](CURRENT-A-INHERITANCE.md) 及其机器证据；该核对未重跑上述实验。
