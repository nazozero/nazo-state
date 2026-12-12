# PR #158：普通写回退与模块隔离的继续研究

当前状态仍为 **HOLD；任务未完成**。本提交只增加已实际完成的性能/正确性证据，不改变生产代码，不采用尚有退化的候选，也不合并 PR。最新直接 main 对照依然显示 SET 的结构性差距。

## 新鲜 main 与完整普通面板

[完整报告](native-owner/REPORT.zh-CN.md)记录 `eb896eca…` / `6abea29a…` 的原 378 格，以及 candidate/main、common/main 两份新鲜 Native81，共 540 格、702 份直方图。六个产品 owner、六个独立 raw reader、五个缓存 owner 均实际 exit 0、waited、quiescent。所有负项与 A/A 保留。[420 项完整指标](native-owner/all-case-metric-medians.csv)覆盖全部 60 个 case 的吞吐、CPU、P99 和内存口径，没有只发布有利项。

| 比较 | 吞吐变化，对 p0 / p1 | CPU 变化，对 p0 / p1 | batch P99 变化，对 p0 / p1 |
|---|---:|---:|---:|
| candidate Native SET / common | +0.97 / +3.68% | −0.99 / −3.56% | −0.65 / −17.43% |
| candidate Native GET / common | −8.14 / −7.14% | +2.87 / +6.40% | +16.90 / +24.55% |
| candidate TCP HASH50 / common | −16.81 / −19.02% | +12.70 / +17.57% | +37.25 / +15.08% |
| candidate Commands queue8 / common | −14.29 / −11.30% | +16.70 / +12.76% | +132.36 / +60.76% |
| candidate Native SET / latest main | **−66.87 / −65.43%** | **+195.88 / +189.48%** | **+348.04 / +223.64%** |

main 固定 `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`。candidate SET 的 CPU 绝对中位 75.345 ns/声明操作，直接对照 main 为 25.465 / 25.616 ns；两亲本、三轮均更差。common 的另一次直接对照为 79.622 ns 对 25.292 / 26.978 ns。旧 singleton 结果没有与本轮百分比连乘。

既有优化仍有效：candidate 对 main 的 PUSH 吞吐 +62.11 / +60.57%，queue8192 +9004.75 / +8812.95%。这些收益保留，但不抵消 SET、小队列、混合写入、NX 和 TCP/Commands 的负项。当前 owner/components 组合不能采用。

这些是 Memory、原 500 ms 格、三 block、完整 p0/c0/p1 的原合同。P99 是整批直方图口径；TCP CPU 只含服务，嵌入式 CPU 含整个 driver。Request P99 的 A/A 最大倍数 3.7014，Commands 为 2.4345；没有把三轮样本当作等效性证明，也没有用波动删除负项。完整持久化、多核争用、百万 resident 和所有活跃模块仍需后续复核。

### 已反证的源码归因

[Native SET 路线核对](native-owner/SOURCE.zh-CN.md)确认原 driver 调用 `Native::set`。当前完整 Search 构建在索引从未使用时已经跳过 ArcSwap/多键事务，但仍走 `borrowed_update → native_update_borrowed → Table::update → put`。main 直接走 `ByteStore::set → upsert`。

四个 `capture_access(self.find(...))` 位于其他 exchange/upsert 入口，不在本轮非 singleton Native SET 普通调用链上。因此那四点的独立源提案不能直接解释这次回退。它保持 source-only、未发布/未采用。已有 singleton 也保留为独立未采用候选，不能当作这次已经叠加。下一步继续核实际生成代码与普通写所需的最小工作，而非重复已被反证的解释。

## TimeSeries 的活跃嵌入式结果与普通负项

[原 18 格实测报告](timeseries-embedded/REPORT.zh-CN.md)使用两个 public embedded API、Memory、原 128×128 查询及包含校验/释放的成本边界。18 格共 18,432 次调用，所有原始 reply/state 与 DUMP/TTL 预检通过。

Commands 吞吐提高 +1241.18 / +1224.06%，API P99 下降 −94.14 / −94.31%，包含校验/释放的 P99 下降 −90.86 / −91.12%。Request 对应吞吐 +1173.14 / +1209.21%、API P99 −94.35 / −93.85%。服务/driver/observer 的 phase CPU 合计下降约 92%；生命周期 CPU 另列，七项不利的 observer/worker CPU 比较也保留。

这不取消旧普通 378 的负项，尤其 Commands SET P99 +13.40 / +16.28%、三轮均差于两个亲本。[普通机器码局部复核](timeseries-asm/REPORT.zh-CN.md)发现 resolver 207→223 B，但普通命中静态路径仍为 34 指令/40 B 栈；Memory 执行函数的地址遮蔽后指令形状相同。它没有证明 P99 因果。独立非递归 registered 源候选正继续做真实构建/反证，未采用。

## Lua 两项独立候选的实际正确性边界

| 候选 | 实际结果 | 当前不能推出的结论 |
|---|---|---|
| [R6 WorkerState 布局](lua-status-layout/REPORT.zh-CN.md) | 32 个实际目标：31 pass、一个精确的既有 eager 冷资源反例；两份 no-Lua 构建；48 owned 阶段正确闭合；4 whole ELF | 布局 40/1264→32/1256 B 恢复不证明普通 KV 的 R5 回退已消除；R6 O3/144 仍需测量 |
| [完成队列按需创建与本地 outstanding](lua-completion-owner/REPORT.zh-CN.md) | 12 pass、0 refutation；两份 no-Lua 构建；28 owned 阶段全 0；4 whole ELF；真实 reactor 完成/连接复用 | 没有强制多个 completion 同时积压，也未测 O3 性能或首次启用成本；不证明 Lua 全模块零成本 |

两项没有相互叠加。R5 的原 144 格普通 TCP KV 吞吐 −9.47 / −10.81%、三个 block 均较差的事实继续保留。完成队列候选只移除无待完成脚本时的队列取锁，worker 实现保持原样；独立正常 full-feature 构建与冷/热实测仍在继续。

Lua 阶段归因研究构建的 CI 成功仍只是远端状态；本提交没有把尚未独立摄取的原始语义/ELF/诊断数据称作已验证测量。已停止的 compact exception/unwind 复现保持停止，没有改名或绕行重启。

## 证据与可用性

本目录保存完整数值摘要、全部配对指标、有限源路线和实际审计回执。`evidence-index.json` 固定原始源报告与发布副本的 SHA256；发布副本只将已收录文件的工作目录链接改为相对链接。其余工作目录链接是原始证据定位符，不能解释为 GitHub 永久下载地址。编译原料可由报告内固定 helper/run/artifact 与原始 SHA 追溯；原产品 raw/直方图仍保留在工作区，未为减小提交体积而删除。

已闭合的 TS 裸 ELF 与四个 ZIP 按实际回收记录退役；[回收回执](availability/ts-cache-retirement.json)固定了当时官方 artifact 的可用性及删除前全文身份，不保证远端永久保留。原报告中的历史“保留中”是当时状态，不覆盖该后续记录。

本次不把功能测试成功、活跃模块的局部收益或普通路径的小改善作为结案依据。所有生产采用仍受最新 PR 组成上的 TCP、embedded、持久化、资源隔离和普通执行路径无实质回退的复核约束。
