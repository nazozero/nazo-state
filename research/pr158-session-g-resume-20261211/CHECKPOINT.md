# 会话 G：TimeSeries / Probabilistic 专项交接

更新：2026-12-11 21:12:17 UTC。main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`，PR head `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`。#158 保持 Draft、未合并。G 独立研究分支和原始结果均保留；最终组合与集成由 A 负责。

## 采用与停止决定

| 研究 | 固定产品对象 | 结论及实际范围 |
|---|---|---|
| HLL streaming count | `7ad07880cfc1fae6214840613ccb15e5967c8adf` | 独立 leaf 已交付，A 已集成到 e08；四个源码/测试 blob 逐字一致。33 AA / 33 AB 达原门；27,784 项独立检查。O3/LTO-off/debug0/CGU128，不能外推默认 ThinLTO 组合收益。 |
| TopK cache | `6f3e7a0807aafeb78c6c3f14b57a4218d0695649` | 继承此前 A 接受的范围：28 个有效 AB，2 个 Sync KV 未决。当前 topk.rs 精确等于该 leaf。 |
| TopK Cow | `7529fb48c9a787aeac1809adf4234bb0f0e5631d` | HOLD。前10 AA /10 AB 数值有效，但主场景吞吐1.0475738708、CPU0.9545965037、P990.8869614698，未达到事前5%/5%/15%收益门。201,557项独立检查；按原规则未执行余28格，未改门槛或再抽样。 |
| TWA | `5f4e63e692ee553e4019dde6493ab9e94262e5cc` 的独立 recipe | HOLD。30 AA /30 AB，吞吐局部改善；三个 Commands Memory 场景配对PSS观测差 +501.5/+668/+653.5 KiB。528行、192次重开、12项ACK门；没有把局部加速当全链路收益。 |
| 编码容量 | `8c10ea01c39e34a34d4f0cc6b14e63a73745cc7b` 的独立 recipe | HOLD。30 AA /23 AB，7格未决。Native普通KV配对PSS观测差 +237/+253.5 KiB，四对同向。472行、152次重开、12项ACK门。 |
| Gorilla word I/O | `c7f2beee91768bf0b73d5db8ad3ca2fc528ab753` | 原候选否决；吞吐比0.76953、CPU比1.29951。容量候选的recipe不自动继承它的整个父树。 |
| Native packed | `8c6b5d27d3cb7fa3b68932164bafcab8c4f77fe6` | HOLD。36格、19 AB（含7同ELF负控）、17未知，共354,441项检查。大型不规则序列分片回复33068→26698B，但P99比1.3459925；短raw吞吐比0.8836746、CPU比1.108368。旧基准与当前Lua/DUMP路径分别记录。 |
| TS binding | `0a457b40439fd92f8b18e8275fc6d7bb06031ebc`，direct parent `7b434a55b2d6718453ed5857234efed7c9eda8cb` | HOLD。默认构建 Hot 的 540 个已执行观测已具完整证据；AB11 / AB21 的 P99 中位比1.161908657 /1.155388765，均超过原1.15上界。每格4/6对方向不利、3/6对越阈，不称六对一致或统计显著。原3格AB未知，按原停止规则不执行cold。 |

当前 e08 的 Cow、TWA、容量及 TS binding 相关源码/测试均仍等于对应父版；packed.rs 不存在。叶子源码核对不冒充组合性能验收。详细新核对在 `current-head/e08-g-leaf-blobs.json`。

## TS binding：资源事实与 Hot 验收

普通 CI `48835111480` 实际16成功、2原规则跳过，9个共同测试和2个私有测试有实际执行记录。此前 SocketAddr 夹具编译失败和 private Clippy 失败均保留。

caller-only资源研究 `48833474090` 为7b→8ca（不是0a的原身份）：41,871项检查；bind 1次/32B→0/0，bind+first requested bytes减少72B，warm 7次/247B不变。full Coordinator 144→136B，TS-only128→120B；已测Waiters size不变。这不是物理内存或合法跨节点查询证明。

all-thread研究 `48844910011` 为7b→0a：138,117项检查，24 ledger、16 trace、4个仪器化测试ELF。requested字节指epoch内非observer出生的Rust内存请求，可能包含夹具/libtest，并非按调用栈归因的纯产品分配。四个arity-error任务的最终requested C−P：full [-176,-80,-32,-128]B，TS-only[-32,-80,-32,-176]B；8个完整配对窗口的总请求字节及字节峰值C−P均无正差。局部阶段及对象数/分配次数的不利记录均保留在原事件表。receiver24→48B；固定源码footprint模型净−80B，未归因的48B差额没有伪称纯产品收益。full/TS尾部仍有280/88B，不称零泄漏；旧caller−72不与本轮相加。

Hot原run `48856166807`，job `150234400138`，study `89db6ef49da2953918b285b357b24cb4c4d3a13b`。默认O3/ThinLTO/debug1/CGU1，全features；24格、6对，12个Commands/TCP KV-only与12个双节点TS场景；全角色CPU、RSS/PSS与合计均保留。KV-only只做DEL/SET/GET。SET每批2条命令的吞吐/CPU分母与整批P99分开，P99不除2。

唯一artifact `16564281902`，516,496,450B，SHA256 `e86994ed5b56cca516c1f1719df46439da9c2e97b28aa1b949363965c2b07ff8`。原artifact只下载一次。首审exit1、无timeout，2,118,873项检查；110,562成员均完成一次EOF/CRC/size/hash；540数值观测、24 AA/21 AB、0算术错误。首report SHA `83057878b5571f0c94e8951830d6358f3f4386f6badfc4029eba1a3952c3dbf8` 原样保存。

首阻断是原producer的等号-only编译摘要漏了实际裸 `-C linker-plugin-lto`。必要3成员窄读证实实际参数相同；8dcc适配只独立重建原摘要表示，完整真实codegen/features/source门不变。原首失败、最小diff、10个首次定向正反例与两路审查保留。补审复用已完成的源cache、全成员/ELF哈希和540数值，仅关闭此前未执行的来源/功能/全局排程门。

第一次补审 `e4444c33…` 已闭合两臂源码、8个逻辑ELF身份/7个实际正文和288个KV观察，但首oracle因原读者遗漏RESP2数值 `+1.25` 失败。3个必要原成员的窄诊断与原服务序列化源码一致；`numeric-simple-reader/`仅加入样本数值标记并改静态import，13个首次定向控制保留时间戳、finite及浮点位要求。两次首失败均原样保存。

余下语义的精确入口先公开在 `f50654ef6a03c2446d094c838526d49c1204362f`，freeze `70060c07…`；18个读取边界与14个恢复控制首次通过，四路静审无阻断。唯一真实续审于21:04:03–21:06:25 UTC执行，exit0、0错误、无timeout，report SHA `69eed7950343eed2bb3673239f74fa78be2424d481b4950242327f3d6e5a43de`。Standalone oracle 24系列/8查询、4个原已执行的Native控制之独立审计、252个TS观察全部闭合；合并继承的288个KV，共540个已执行语义门完整。Native四项是untimed功能控制，`persistent_reopen=false`，不是新增性能或持久化测量。全局1,736命令、1,673子进程及540观察的生命周期已验证，无未分类命令。61,512,449是按范围分列的证据断言次数，不是独立实验数。

原2751个source cache、8个ELF身份、3472个命令成员绑定、288个KV语义和540个数值均直接继承。新读取仅为未完成语义所需100421成员/941182513B，3个本地oracle成员复用；不重算指标、不复跑产品、不读直方图或重哈希ELF。完整report/约100MB读ledger留原目录，恢复索引以17个source keys与1673个process引用保存，未另归档。小结果及最终解释审查见 `ts-bind/hot24/semantic-continuation/first-result/`；`summary.first.v2.json` SHA `2ddabfb9516ac6d436b324183ede299b21bda4ef2837a2e5e844159af61303c0`。

AB11/21的原数值未变，现在才具备源、语义、自有AA、采样与全局门支持。全部方向不利中位数仍见原首摘要的 `/numeric/all48_stage_entries_and_all_small_adverse_medians/`；没有删小反面。ACK-close/SIGKILL/reopen与原WAL size/hash/stat收据保持；已由原runner删除的WAL正文不可另行哈希，不证明断电恢复。

原AA15/16/17分别因PSS或P99不稳定跳过自己的AB，36个未执行观测槽及3格未知保留。AA同ELF漂移不归因候选。Root已按原f429条款终止尚未执行的cold研究，决定见 `decision.root.json`（SHA `c2a2fe05…`）。cold未验证；这次失败的exact candidate不交付集成。`all_observed_gates_complete=true`，`all_Hot_complete=false`，没有全Hot通过或全局帕累托最优结论。

## 架构判断与边界

1. **直接使用已有编码的必要信息。** HLL单键计数避免完整可变状态实体化，保留缓存、稀疏合法性、64 rank统计与原估计顺序。已测cached dense配对吞吐比为Native80.016898、Commands12.735805、TCP1.828353；接口固定成本使收益不同，不能把倍数相乘或外推其他工作负载。
2. **可选编译、首用资源与执行成本分别验收。** 继承既有TimeSeries/Probabilistic feature边界。TS binding仅检验注册/所有权表示的局部费用；布局缩小不等于全服务热路径更优。A的共享worker、serve退出/join和最终组合拥有独立验收责任。这里没有“全功能构建绝对零开销”结论。
3. **浮点顺序与概率状态属于语义。** TWA边界邻点、LATEST一致快照、精确浮点归约次序，以及TopK的碰撞/RNG/衰减次序均不能为了吞吐省略。容量预留、预计算或Cow可以移动成本，必须同时计入普通KV、更新、持久化和驻留内存。旧五个PSS反面40次中RSS/HWM计时前后不变，PSS39次不变、1次+2KiB，原包没有smaps/ELF，不能归因堆、代码或噪声。
4. **Native传输的成本下界由当前所有权决定。** 当前借读回调持有store guard；可行方向是在一致快照内只复制选中的编码字节到有界owned buffer，释放guard后再I/O。整值Arc、持锁慢写、把过滤/聚合推到协调端都需要计入写者等待、pinning或额外网络/CPU，不能隐去成本。
5. **直接转发chunk尚属后续方案。** 完整连续chunk可考虑复用现有编码；边界、过滤有洞、TWA邻点、倒序/COUNT错误次序仍需既有selector。短块/高熵块应按真实描述符+payload成本比较，压缩字节与展开逻辑量需双预算。当前≥2^53路径已用DUMP，不能照搬旧sample-raw基准。最新e08相关12个blob与7b一致；两TS-only peer的有效跨节点查询仍受远端Lua路由依赖约束，arity测试没有证明此路径。

Native的原生peer ABI/版本和fallback、caller ACL与一致快照、双预算、owned buffer生命周期仍需A/C共享决定；请求见#158评论7630619640、7632710221。没有新chunk候选或新收益宣称。详见 `native-chunk-feasibility/HANDOFF.md` 与最新source inheritance收据。至21:09:16 UTC，未见A/C对该契约请求的新回复；这项后继实现仍属未完成依赖，不能宣称专项已实现全部原生跨节点能力。

## CI、证据与继续入口

- 当前e08的原PR Engine `48845239833` 为failure：18成功、macOS `150195710522` cancelled；该job steps为空，唯一日志访问404/BlobNotFound，原因未知。21:09:16 UTC再查该head共4条workflow，结论未变；见 `current-head/final-e08-recon.json`。没有触发重跑。其他同SHA Engine `48836228236` / `48845229395` 与Redis `48845239838` 的成功分别保留，不覆盖该失败/取消。
- 精简当前状态见 `CURRENT.json`。Hot首失败在 `ts-bind/hot24/first-result/`；原公开full reader、metrics reader、compiler-view-adapter及补审分别保留版本与首运行。
- 完整原raw/log留原CI artifacts及已有外部文件；不重复下载、编码、重装或上传。Native既有归档和已闭合HLL/TopK/TWA/容量的原证据定位继承历史检查点，不另归档。
- 后续动作：A使用已交付HLL/既有TopK leaf，并自行验收共享组合及当前CI取消原因。Native后继方案待A/C确认具体peer契约后再建立新的独立候选与事前验收；本轮原候选、真实失败和已闭合研究停止，不重新抽样。只交付独立有效leaf；不另开PR、不由G合并#158。已闭合实验及真实反例不再重复。

## 最短证据入口

| 范围 | 当前可直接读取的证据 | 原实验定位 |
|---|---|---|
| HLL / TopK cache | `hll-stream/HANDOFF.md`、`hll-topk/followups-summary.json` | HLL run48820270151 / artifact16545976003；产品7ad /6f3 |
| TopK Cow | `topk-cow/HANDOFF.md`、`topk-cow/completed-artifact-receipt.json` | run48827945290 / artifact16550206027 |
| TWA / capacity及旧反例 | `twa-capacity/README.md`、`twa-capacity/twa-capacity-closeout.json` | run48772292795 / artifacts16520313211、16520353985；旧HLL/TopK定位在closeout |
| Native packed | `packed-review/RESULT.md`、`packed-review/main-closeout.md`、`packed-review/untimed-transport-closeout.json` | 原study c847e20f48c6efda07362f6c823f10a352cf8e9f；既有证据保持原存放处 |
| TS binding | `ts-bind/all-thread-audit/first-result/OUTER-FIRST-HANDOFF.md`；`ts-bind/hot24/semantic-continuation/first-result/HANDOFF.first.v2.md` | caller48833474090；all-thread48844910011；Hot48856166807 / artifact16564281902 |

历史详细检查点保留在本次精简前的Git提交f50654ef中。继续时先读本文件、CURRENT和相应小交接；仅当具体疑点需要时定位原raw，不完整重载历史。
