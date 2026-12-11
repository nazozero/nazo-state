# PR #158 · 会话 G 续研检查点

更新时间：2026-12-11T19:59:45.600302+00:00

## 身份与结果边界

- 已核main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`，#158 最新 `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`（A已集成HLL/Memory；G各pair基准不变），open/draft；仅A最终集成，G不另开PR、不合并。此前7b于16:18UTC推进，其13/13能力格及correctness/release已过；A随后推进d349，PR仍未合并。G新增HLL7ad已满足本次33格专项门，A现已集成；两生产/两测试blob逐字一致，默认组合性能仍未通过。
- 旧算法基线3207；新HLL基线3207；新TopK基线6f3。完整性能合同Rust1.100.0、O3/LTO-off/debug0/CGU128，不能等同默认ThinLTO最终性能验收。
- 结果分支 `research/pr158-session-g-resume-results-20261211`，本文件所在提交即当前精简结果版本。原产物不重复上传。

## 已闭合研究

|项目|结论|证据|
|---|---|---|
|TopK cache 6f3|已交A；保持有效|原28有效AB无越门退化，2 Sync KV AA未决|
|HLL e87/ba452|HOLD，不重跑|33AA/27AB，6未决；Commands Memory/Write refresh六对均退化；hll-topk目录|
|TopK exact-zero / endpoints4540|HOLD，不重跑|36AA/33AB，3未决；small/matched四对均更慢，另Sync P99反面；hll-topk目录|
|TWA5f4|HOLD|30AA/30AB、528行、192重开+12ACK；三个Commands Memory PSS反面|
|容量8c10|HOLD|30AA/23AB、472行、152重开+12ACK；Native普通KV PSS四对均增，7未决|
|Gorilla word I/O c7f|拒绝|规则读取吞吐0.76953、CPU1.29951；不重跑|
|NativeTS v1 6d3|正确性成立，性能目标未过|旧regular shard响应8795→33058B，成本转移|
|NativeTS packed8c6|HOLD；新真实反例|自身CI48810868982成功；新12格仅2AA/AB有效且有退化，10格未决；packed-review目录|

旧四包复核共73,656检查，HLL/TopK 1,368行/480重开+24ACK；TWA/容量1,000行/344重开+24ACK。五个内存反面40次中RSS/peak RSS计时前后全不变，PSS39次不变、一次+2KiB；差额已在setup/warmup后存在。原包缺smaps/ELF，不能归因堆、代码或噪声。原KV计划仅DEL/SET/GET；双方完整Commands原有空TS coordinator保持，候选未改构造器。

| artifact | run | bytes | SHA256 |
|---|---|---:|---|
|16520313211 TWA|48772292795|5930638|c54cc65c9d8e6ba8134a735078f2ba4b59a97404961c2e589fbe0c5545d3cc38|
|16520353985 capacity|48772292795|5224654|3a0c7d54ee7e595194650fa1195e808dc9f23c1ceaf9b727d1786f486a26ec34|
|16522572602 HLL restored|48781112904|7764588|c66b296e1b645b000eed740d4bae3fed3a04ad48aa989b7436eb8d038f850f03|
|16523641841 TopK endpoints|48782200838|7088407|1caff1031d57a3d32db9c8f1593eaa9cf801fbf1e5540eb3c12ab00e79a32a09|

## 本轮Native精确身份与断点

- 产品 `research/pr158-session-g-resume-20261211` → **8c6b5d27d3cb7fa3b68932164bafcab8c4f77fe6**，tree512528bc25c95f662600076114606fc2fe125a53；仅修32c packed的fmt。CI48810868982：correctness和ThinLTO release实际success，optimized/native-service按push规则skip；25个Native相关不同测试逐名通过。
- 研究 `research/pr158-session-g-packed-study-20261211` → **c847e20f48c6efda07362f6c823f10a352cf8e9f**。父6d3与8c6同绝对路径、完整feature构建，原manifest/真实ELF已核。主输出 `/workspace/scratch/024e410a9d99/g-packed-study-results`，已complete=true，15:51:16UTC结束；**不要重跑已完成构建或面板**。
- 首轮独立完整复核347,170 checks/0 errors。28互操作、54连接、408响应流。full10中short-raw吞吐0.883675/CPU1.108368，large-irregular P991.345993、分片字节0.807367；其余8+mixed2 AA未决。见packed-review/summary.json及RESULT.md，完整first review及原始记录已保存在external-evidence.json指向的新证据文件。
- 18格Native/Commands×Memory/Write/Sync×KV GET/KV SET/TS range已于15:58:49UTC结束、complete=true/status complete_with_inconclusive_cells，输出 `/workspace/scratch/024e410a9d99/g-packed-controls-results-v1`；独立复核已完成，14有效AB、4AA未决、256行/168重开；完整普通路径结论见packed-controls-review。
- 新6格TCP KV-only独立合同冻结于15:52:10UTC、读取性能结论之前，SHA91b239c43b2cda3a0d1f48edb1949067a4c3d3bf2d418c41334e6214ff28847a。工具在packed-idle-tcp-controls，21项preflight通过、两轮只读审查后真实执行已于16:04:29UTC完成；3有效AB、3AA未决、72行/48重开。它不seed TS/TopK/HLL，但不冒充feature-off/零构造；TCP CPU/PSS只计server。

## 新独立成果及待验候选

1. HLL stream产品 **7ad07880cfc1fae6214840613ccb15e5967c8adf**，treeaaf5110d10631e5b1c809465c834d5833f45ddb5，父3207；分支research/pr158-session-g-hll-stream-20261211。只改单键入口+私有借用读取器；直接64桶统计与规范输出，保留全部稀疏验证、3000边界、64rank、header、cache高位、TTL/WAL。原16方法体未改，10项差分/持久化测试源码。自身CI48817469548已completed/success：correctness150096949718和release150096950514均success；correctness原日志中10项HLL测试逐名ok，release未把这些专门HLL测试列作实跑。
2. HLL研究准备 **5826c8c92c02d48efec8c3772d17a08d15bd251d**，tree51b7e7b488a2843a5bb07afc6c31b8dc1b9b0a74，分支research/pr158-session-g-hll-stream-study-20261211；33格6对AA1s/AB3s、source-v1，原helper不改、精确checkout不overlay。28静态门+独立二审完成；7ad真实correctness success后录入exact job URL，已冻结启用并发布，专项run48820270151/job150106892809已success；首轮27,784检查，33AA/33AB全可判、无越门负面/未决，792测量+48smoke、288重开+12通用durability。详见hll-stream/HANDOFF.md；旧候选HOLD不变。
3. TopK Cow 6f3→7529 的原轮 run48827945290（study7bebb，artifact16550206027，75,935,623B，SHA699bf1d4…）首次用公开冻结33d63 verifier复算，201,557 assertions/0error；10AA+10AB全可判且无越门退化，但wide borrowed吞吐+4.757387%、CPU降低4.540350%、P99降低11.303853%，未跨原5%/5%/15%主收益门，严格HOLD，不集成、不重跑、不触发28格。528补充selftests、48机制完整byte/RNG窗、48持久化重开、12通用controls、9实际ELF/10aliases及1814成员CRC通过；所有19个幅度较小的不利指标项也保存在summary/HANDOFF。范围仅Rust1.100.0 O3/off/debug0/CGU128完整features，非默认CGU1性能结论。首审完整report SHA657a0eb2…和唯一原ZIP保持现有scratch路径，可由原包复算，无需重归档。 详见topk-cow/HANDOFF.md；候选7529分支独立保留，未混入生产。

## 执行规则与下一步

同机统一 `/workspace/scratch/pr158-coordination/heavy.lock`，device65040/inode149832；不删除/替换。研究源码/结果各独立worktree，原生Git读取；push缺凭据时只通过授权连接器工具间直接UTF-8差异发布，远端tree逐一等同本地后原生fetch；不经上下文转移源归档或二进制。共享owner/runtime接口仍由A协调。

接续：Native主+18+6已全部完成并独立复核（354,441检查），结果HOLD；新完整证据已保存一次，134,197,134B，SHA97dc8099e332c220f49a996815914e1f171766188c36ea5f22672d6a1ebdd827，含3971普通/唯一ELF成员及4个硬链接，10个唯一ELF/14逻辑路径；无Git源树/target/旧CI包。外部收据与URL见external-evidence.json。HLL隔离33格已满足专项门，独立交A；TopK前瞻10格已首次独立复核，主收益未越冻结门，按合同HOLD，28格未获执行许可；不重跑。保留所有负面/失败/AA未决；不重复已闭合研究，不以准备态或正确性冒充性能。

## 按需资源架构观察

已实际读取A的fcc83e：Waiters持Arc<Coordinator>，Coordinator默认另建bytes Arc<AtomicUsize>，bind再建Arc<Execute>闭包；队列/channel/四worker已按首次分布式dispatch启动。不能把完整构建的未用TS称为零资源，亦不能把旧PSS差额归因这些双方相同的构造。PR7626691356及7626847423已协调A/D/F。新增窄私有候选仅评估用既有Arc<E>的Weak<dyn私有Executor>省去bind闭包分配，保留Waiters/EngineSource/View/runtime/bind签名及独立预算生命周期；A在7626924456已明确允许该G私有scope，A负责共享Coordinator惰性owner。G已发布直接父7b的fe94110dc私有Binding候选、默认release双profile研究4a2befe9；A于7627258331确认公开构造不跨Waiters共享Coordinator。原ordinary CI48829916452 release/strict union成功，但correctness与多个能力格因新共同测试两处SocketAddr string.into E0277失败。专门48831307928两profile也都父test-only overlay编译101、0exact，无资源/性能结果；原artifacts16550040189/16548175939及SHA见ts-bind收据，不覆盖。独立fixed8ca已只修两处地址构造；其普通CI48833333656又在private合同测试的unnecessary_unwrap lint失败，default能力格150153315992成功且9共同+2私有测试逐名ok。checked0a457b40439fd92f8b18e8275fc6d7bb06031ebc（direct7b）只改private测试控制流，生产和九common逐字8ca，普通CI48835111480 已完整completed/success：16 jobs成功、2个既有push跳过项；新增11项binding测试逐名ok。原默认资源study7c6d34a2/run48833474090保持原8ca输入，两profile已成功并首次独立复算；不因纯style修正重复。private人工交错契约不变。新全线程首用原轮已独立复核；hot第三次隔离运行进行中；两次输入失败都发生在产品构建前，cold仍disabled。

HLL交付评论7627765169已获A7627860240确认：只接7ad两产品文件和必要测试，最终组合由A验证。TS具体字段delta于7628035540交A，尚待新真实验收。必要成本分析见COST_BOUNDARIES.md，不从静态少分配直接推导端到端性能。

## TS Weak Binding：原资源轮已独立闭合，仍待完整验收

固定study7c6、product7b→8ca的原run48833474090：**41,871 assertions / exit0，42 exact，4实际测试ELF完整hash/CRC，20/20 caller/layout门通过**。独立verifier18651、source/cache/原ZIP全绑定；首审报告SHA83a40f821c3d9103b8a331366ccd89160d88e1edf482eca0a57306e9e50fa8d3。未改parser，未重跑产品；复用2651已审源blob，仅新增2blob body。详见ts-bind/resources-audit/fixed-resources-closeout.md。

| 实测局部指标 | 父 | 候选 |
|---|---:|---:|
| bind调用线程alloc calls / 请求B | 1 / 32 | 0 / 0 |
| 首次dispatch调用线程alloc calls / 请求B | 30 / 11375 | 30 / 11335 |
| bind+首次请求B | 11407 | 11335 |
| warm调用线程alloc calls / 请求B | 7 / 247 | 7 / 247 |
| TS-only Coordinator B | 128 | 120 |
| full-service Coordinator B | 144 | 136 |
| Waiters B（TS-only / full） | 544 / 1256 | 544 / 1256 |

Coordinator alignment实测8不变；**Waiters alignment未打印仍unknown**。两profile均默认release O3/ThinLTO/debug1/CGU1；资源probe仅caller线程，不覆盖worker初始化/接收器payload全成本、退出、RSS/PSS、CPU、吞吐或首用P99。candidate测试ELF较父+82896B/+67640B，但两臂test roster10/11不同，不能归因生产binary。后续0a只改私有test style，生产及9common逐字8ca；0a不替代原实验身份。

原第一次study4a/run48831307928两profile都因两个SocketAddr E0277父fixture编译101而止，**0 exact / 0 ELF / null resources**。独立完整源审35,328检查，2651blob身份与body hash；保留audit首次130中断及ANSI诊断解析历史。失败不改判，不重跑原轮。原两ZIP、成功两ZIP及4实际ELF均只引用原artifact，不再次归档。

下一步：checked0a ordinary矩阵已完整success（16成功、2既有跳过；无失败）；私有arity-error四worker全线程facet已首次独审闭合，见下节；完整功能未仪器化24格hot当前第三次隔离运行，true cold仍conditional。任一确认的拒绝结果允许按原stopping保留尚未执行facet为未验证，不将局部资源改善视为专项/组合通过。A继续负责外层Coordinator惰性owner和最终组合，G仍不合并。

结果分支仅保留研究文档/审计，不是新的产品候选。本分支CI push过滤只排除其自身完整分支名，避免每次小收据更新重编相同旧产品；PR、产品及其他研究分支的CI条件不变。新ordinary收据见ts-bind/checked-ordinary-completion.json；native-service及optimized-correctness是原工作流push跳过项，未冒充执行。

## 全线程首用：首次实际独审完成，数值边界完整保留

原研究4f24e8b374f755b6d4341e77c2912520c3436947 / prepared7333c1ce，固定7b→0a；原run48844910011两profile completed/success。预先公开fa9的独立读者22e63c18在未改parser/未重跑产品的首次原件审计中通过 **138,117 checks / exit0**；24 ledger、16完整trace、4实际ELF、原source/profile/完整inventory均核齐，无失败/orphan/unknown。完整report SHAee1cb75eeaccab24712479331bf09f01ab833834380ea3858a82dd83c44438aa仍在外部文件，首启动/完成/log、每phase四对向量及全部正差见 **ts-bind/all-thread-audit/first-result/**。原ZIP各只下载一次，不复制ELF/完整report/source cache。

| profile | 最终累计请求分配 C−P，四对 B | 最终请求字节峰值 C−P，四对 B | 最终两臂相同残留 |
|---|---|---|---|
| full-service | −176, −80, −32, −128 | −117, −58, −24, −101 | 4对象/280B |
| timeseries-only | −32, −80, −32, −176 | −70, −80, −101, −190 | 3对象/88B |

布局实测Coordinator full144→136、TS-only128→120；Waiters1256/544不变，align8已实际确认；receiver payload24→48，不能隐藏。固定源码footprint模型：Coordinator−8、bind Arc closure−32、**单个**共享receiver+24、四worker各少一个fat Arc捕获−4×16，合计−80B。旧caller−72不与本轮再相加。

所有7阶段的累计requested/live/byte-peak C−P无正差；局部峰值活跃对象+1、dealloc+1，阶段增量+8B/+48B及+1allocation均保留。事件没有allocation TID/callsite，48B偏差未归因；observer=false仍含fixture/标准库，不能把product_new字段叫纯生产。尾部88/280B并非零，不能宣称零泄漏。数值资源门原为none：这是完整私有错误任务facet及净字节事实，不是新造数值采纳门，更不是合法查询、PSS、CPU或P99通过。

原artifacts：TS-only16555597914/51,015,668B/SHA1a04be7606525a2ddd9f6b5f6bd07f8fa5e6dd36afd2ef1ffd3272597bd0e0a2；full16557309652/125,717,314B/SHAc3cf1f2c7bec964ecacbf33797c57142783b51b298d079e009381c825a9ed09c。原metadata及因果解释/四个源码blob小收据均已随本提交保存。

## Hot24：两次输入失败已保存，第三轮保持原冻结合同

1. 初始active62842f79 / prepared5950aba8，原run48851457700：授权通过后fetch本地历史713a2bcc失败（upload-pack:not our ref）。artifact16559725229，220,863B，SHA02d99b917dac813a767f9b2188867ae35e45ce847ceb89341d74421af41da934；13成员已唯一stream/CRC，0build/0ELF/stages=[]，全部51阶段未完成。713与公开c847整树同为dfa4907；仅四个继承ref改为c847，helper字节及measurement不变，两份窄审通过。
2. active15a8f404 / prepared19287b6d，原run48853300568：source preflight通过，helper receipt因dict重复bytes关键字失败，仍0build/0ELF/stages=[]。artifact16559278097，223,102B，SHAc4c145e2c68d228ff11fa5a9054ac71c882eeed57f2e48e471c6d81e40b40c05；14成员唯一stream/CRC。仅dict(**value,...)改为dict(value,...)，其他11运行文件不变；实际CPU6–8原生Git装配9文件/9收据通过，SHA4ed887a0dab0218b63faa8e7a6425c7a3e03b11ca7486d30c17410b3303f57b2。两份独立窄审及原失败在study review/helper-materialization-v4。
3. 当前active **89db6ef49da2953918b285b357b24cb4c4d3a13b / tree8b9771cfa5563af148278c42d14601d8d3f7c69f**，prepared **0ef3c05684f520e35abb65ade45fc975f70fa6b1 / tree4686209e9418f9bd3a6303fd92334b5da4a5edd7**。本地和远端整树相同、clean，prepared未挂ref；只快进G独立hot分支。新run **48856166807 / job150234400138** @19:15:08UTC创建；19:21:30UTC实际查到工具链/授权通过，原24格执行步骤in_progress，未据此推断build或测量已完成。

当前runtime freeze9922fb6a580abdfd3952f88578e168ca95ad89a1fd44a14d8afe53194fe27705，contractf4295bb1dfc0665bbbe9d33c5c9f2d68fddea5fe34b09ebda70010aa5d7265c6；原measurement **29da91b047ee113be2d4ee661a7c3764e0109b0e47e32caad89763311217f35e** 不变。24格/6对/默认O3-thin-debug1-CGU1/全角色成本/KV未用TS/原持久化门均未降；cold仍disabled/conditional。两个原失败不是产品或性能结果，未重跑原job。

首失败628的独立prefix读者已预先发布6fda1ed（prefix5f4e/Evidencecca917/freezecb06/HLL二审e245），随后首次实际独审 **11,209 checks / 0 errors**。只复用原13成员cache/一次stream证明，未重新打开ZIP；2737原source完整绑定，新增39blob摘要，CRC provenance仍为root原读。原manifest/source-preflight阶段当时未执行，完整保留0build/0ELF/0AA/0AB和51未完成；不是完整Hot或产品通过。小report/launch/completion/log见prefix-reader/first-result，不复制大source cache。

本提交在读取第三轮实际数据前冻结独立metrics读者 **045ba3976490ae60c5010beadcf0add87343a02afe711e2211d8c79cb55d61d7 / freeze8bfa73f2**，只接受原f429完整contract；TWA完整及增量终审c3b575、root关键10函数定向复核8fbd已收口。保留原直方图时长不可能的反例和最小修正：桶下界×count总和≤整段秒数×1e9+1ns。门限、分母、24格/6对均未改。60算术/3排程/6身份/9新增反例模型明确绑定原版本，未冒称在最终版本全部重跑；完整旧module以final+精确reverse diff重建，不重复存放。具体模块/小收据在metrics-reader；不能把独立数值通过等同来源/实际ELF/语义/持久化或全部schedule通过，完整outer仍并行终审。精确运行链与原失败见publication-and-original-failure.json。

## 当前协作与下一步

19:22UTC再次实际查询：main6b95449d、PR head e08ec3a4，open/draft/unmerged。A已接HLL四个源blob逐字7ad；原组合ordinary48836228236实际16成功2原规则skip，但A默认main→7b全局负面仍不改判。Native旧packed HOLD/真实大时间戳与transport反例保持；A/C的peer ABI、caller ACL/一致快照、双预算、owned-buffer接口协调评论7630619640尚无新答复，不并行创造共享协议。

接续只做当前hot原run及独立读者、条件cold和A共享接口协作；不重跑已闭合HLL/TopK/TWA/容量/Native研究。完整raw继续留原CI artifact，精简外部证据以可复算为准。所有本机动作仍轻量CPU6–8，heavy.lock未占用；最终集成仍仅A负责。

## 冷启动方法可行性（未启用）

接续入口另见CURRENT.json。19:35:32UTC第三轮Hot仍为执行步骤in_progress，未据此推断完成。现有c847网络client即使warmup=0仍先exchange一次；duration=0被拒绝，cap1只限制后续timed loop，因此不能靠参数把它改称真实cold。若冷facet获准，需独立冻结无先行分布式请求的Rust单请求client；原1000 fresh P99门不降低。既有cf95 sampler已经使用group CPU clock，可原样继承；一个轻量owned Python child+joined worker的11/11 OS接口核验已完成，不是Nazo-State性能数据或新sampler。原静态证据、源、首收据及官方接口引用见ts-bind/cold-feasibility。当前Hot代码/指标/门限均未改；没有新冷budget或产品执行。

## 完整Hot读者最终冻结（原第三轮数据前公开）

完整四模块已冻结并两路终审无静态阻断：Source6c6bb851、Functional68ccf24c、Outer970200bb、RESP0bb00ffc；最终freeze **61bbd0271c5091fdf1921735e1e7f6a4fe384e7fb9b0eb06c3467c4aceb532a4**，研究identity01cb274c精确绑定89db→0ef→15a8及产品7b→0a。30文件289,594B、delivery SHA **cc8b1c71eb3d10f93c13def0d1204b7bf51d0055ecf706b53243b1e0ea47eb6f** 及完整CLI见ts-bind/hot24/full-reader；Evidence/metrics/Objects引用已公开文件，不复制。

原审查缺口（多余成功命令、编译参数形式/末次值、build进程组/CPU和生命周期、全观测族隔离、WAL/退出/重开/capture时序）已闭合。仅必要HLL18/TWA25/execution17聚焦模型各首次通过；旧广模型失败、snapshot夹具KeyError及无效旧负例保留，不改称通过；旧版本用原freeze+可逆精确diff重建。最终HLL审查d00c2f38、TWA审查b6e481b4；TWA的producer作者边界已披露。这些全是读者静审/纯模型，不是产品结果。

19:49:01UTC原run48856166807仍执行中；此冻结发布前未读取第三轮ZIP/性能数据。下一步仅下载一次原artifact、用预先公开读者首次完整审计，保留首report/log/失败前缀。完整检查包括实际8逻辑ELF角色、全源码/真实compiler、四组untimed Native、三次untimed网络捕获、完整RESP/样本/DUMP、真实SIGKILL和原目录重开、全角色CPU/PSS与六对AA/AB。成功时被删除的WAL实体不能重hash，只验证原hash/stat/ACK后重开链；不宣称断电一致性或每个计时网络字节都已单独归档。

## 首审启动与环境接续

完整读者093aa7f已先行公开。一次性launcher d3bebf62及计划/源可用性收据随本提交保存：2722缓存blob不重hash，29必要新blob及9helper本地type/size存在，未fetch；只AST/静态核过launcher，没有调用读者、模型或第三轮原件。唯一首审输出为g-results/ts-bind-hot-original-first，必须保留首launch/completion/stdout/stderr/report/cache，不自动重试。

19:58:29UTC原run48856166807仍在冻结24格步骤中。接收前发现共享盘空间紧张，已仅移除G已闭合Cargo cache中424个非执行rlib/rmeta/d，回收577,581,056B，35个ELF全部原位保留；完整cache删除因未匹配一个ELF而在删除前中止。当前约2GiB可用，原源码、raw、原CI包、已保存证据均未动；未稀疏化或迁移任何worktree。完整清理清单留外部文件，仅小摘要及SHA见environment-management.json。

## Hot24 首次实际独立审计：失败保留，未采纳

原run48856166807/job150234400138已completed/success，20:05:35UTC观察全部步骤成功。唯一原artifact16564281902，516,496,450B，SHA e86994ed5b56cca516c1f1719df46439da9c2e97b28aa1b949363965c2b07ff8；API metadata/digest及一次下载收据见ts-bind/hot24/first-result，原包不重复下载或归档。

预先公开读者首次实际执行20:06:03–20:06:56UTC，exit1、无timeout，2,118,873 checks。110,562原成员全部一次EOF/CRC/size/hash完成；源码cache2751=2722继承+29新。完整首report 20,312,006B/SHA83057878b5571f0c94e8951830d6358f3f4386f6badfc4029eba1a3952c3dbf8，外部保留；本提交只交付首摘要、原始launch/completion/log及定位，不重装大证据。

唯一首阻断：producer compiler view与独立actual argv解析的map不一致。完整两臂compiler/8逻辑ELF关联未完成；7实体ELF的body hash已验证但尚非完整source-bound。功能与最终全排程门未运行，不算通过。原命令1736 start/1736 completion、0进程失败不替代隔离验收。

数值层0算术错误，540有效观测、24AA/21AB。AA15 coordinator PSS1.056518603；AA16 coordinator PSS0.936978221且其他peer/total RSS/PSS越界；AA17 P990.768649894，原规则均只跳本格AB。条件数值负面：AB11 TCP Sync KV SET P991.161908657；AB21 two-node Write large-irregular MRANGE P991.155388765，均超1.15。来源/功能尚未完成，暂不称完整性能否决；所有小幅不利median及逐对值完整保留。

20:14UTC窄诊断只必要补取3成员23,590,945B（包括原inventory索引），没有重扫其110561指向body、ELF或数值。baseline/core确实含裸-C linker-plugin-lto，真实effective=yes，原producer仅带等号视图缺该键；原opts/cfg/features相同。首失败不改写。后续仅允许独立最小表示适配，并补未完成来源/功能/全局生命周期门，继承首次hash与数值，不重跑产品、整个审计或已闭合指标。candidate仍HOLD；cold未启用。

## 原编译摘要的最小表示适配（真实补审前公开）

新Sources8dccb7fe只改actual_compiler末尾：从同一完整原argv独立重建producer原等号-only摘要，再与原summary逐项精确比较；完整actual last-effective map、裸flag真实含义、默认profile/features/source/body/路径/进程门全部不动。1301B精确diff、freeze5ce163de、诊断3成员原计划/收据和模型均在ts-bind/hot24/compiler-view-adapter；23MB inventory及原manifest/JSON仅外部hash/path，不重复存。

HLL独立窄审d8c1c038、root2e6bd42c无adapter阻断。10个必要定向控制首次通过（2正、8必须拒），不是重新执行全读者或产品。旧6c6b和首失败83057878均原样保留。补审Evidence/overlay/coordinator还在终审，实际补审未启动；不得以本适配宣布source/ELF/功能/性能完成。三格原AB跳过始终未验证；0a仍HOLD，cold未执行。

## 必要外层补审的独立冻结

Source adapter e2cbd99f先公开；补审freeze **465bd6f678c2f8ebd096e6f5b0b0f6f22d5da0581d0605e6a6918359416eb2a6** 在ts-bind/hot24/unfinished-gates-supplement。Evidence58893/overlaya9e/coordinator2b9/launchere19，完整依赖引用原公开文件；20文件162,901B。HLL3c9d、TWAebfefc66、Root27ad无静态阻断。组件21例、coordinator22例/2391断言各首次通过，不重跑已闭合模型。

仅继承首report8305内已闭合study/2751sourcecache、110562全成员/7完整bodyhash和540数值；补未完成source/function/global排程。3472个原command成员路径/SHA/size按原字典精确重建或必要单成员补读；不是新union扫描。7个实体仅最多新读28个返回魔数字节，不宣称等同物理IO。原非ELF成员宇宙只是读取上限，具体新读逐项记ledger，禁止全扫/全ELFhash/重算metric。

所有present stage外门完整且收尾成功才保留完整标签；后续失败撤回eligible反面，原negative不删。只有AB反面可归因候选；AA15/16/17未执行的36个AB slots仍未知。实际补审尚未执行，唯一launcher要求已公开freeze精确匹配、CPU6–8和独占新输出目录。

当前e08新核查：HLL4/TopKcache1个blob与accepted leaf逐字相同；Cow/TWA/容量/binding相关源码/测试仍为父版，packed.rs不存在。Native相关12个blob仍与7b相同。小收据见current-head及native-chunk-feasibility。另原PR Engine48845239833实际failure=18成功+mac150195710522取消；steps空、一次日志404/BlobNotFound，原因未知，未触发重跑。同SHA其他原成功不覆盖此失败/取消；已向A评论7633616584。

## 首补审真实结果与时序数值表示断点

cf3b91e公开冻结后，唯一补审20:42:16–20:42:22UTC执行，exit1、无timeout，新增335,125检查。两臂来源/编译器与8逻辑alias、7实体ELF关联完成；2751源码cache继承且0新hash，3472命令成员精确绑定。新增必要原成员读取4516个/20,515,678B，7魔数前缀；没有全ELF/hash或hist/metrics重读。首report e4444c33a8b65b346f2815482980ae6705e2f472a8dbaebd8dc94ab830b4479a（738,881B）、ledger328728e8（6,554,534B）原位保留，小交付在unfinished-gates-supplement/first-result。

288普通KV观测功能通过；standalone oracle 首个样本在数值回复marker门失败，尚未执行float/finite/bits检查。原producer已执行的4 Native controls独立验收未完成，252 TS观测因缺oracle保持未知，最终全局排程尚未闭合；所有派生eligible反面已撤回。原540数值、3跳过AB及36缺位不变。

必要窄诊断仅3原成员572,362B，SHA/size/CRC/EOF与前ledger精确一致。首查询TS.RANGE g:regular:0 - +有1024行，首timestamp1700000000000，数值是RESP2 simple string +1.25，其f64 bits000000000000f43f等于冻结fixture。原decoder能解码+，sample_range白名单漏+；原7b与0a同blob的numeric/sample输出代码亦明确使用+。这是首样本表示缺口，不代表全oracle/252TS已经通过。原失败不改写；将只修新reader该marker并续查未完成语义/排程，Source/ELF/288KV/540数值不重跑。

## 时序数值reader最小修正已冻结

新的RESP d107只在sample_range数值marker集合加入+；新的Functional cd986仅改静态import，其余函数体逐字等于68cc。旧module保持原样，有限值/f64 bits/u64 timestamp/row形状/完整raw门均未放宽。freeze3fd5eb0a、1179B精确diff、13例/4147guard首次定向收据7034以及HLLffce/Root851f无阻断审查在ts-bind/hot24/numeric-simple-reader。已提取首完整response的1024样本逐时间戳/位校验通过，旧reader仍拒；非数/NaN/Inf/1ULP/错timestamp/负零位误差保持拒绝。这不是其余oracle、4 Native独立验收、252TS或全局排程通过；薄continuation尚未执行。原producer实际已运行4Native控制，只有独立验收未完成，不能把它与36个原未执行AB窗口混同。


## 2026-12-11T21:03:03.996670+00:00：仅未完成语义的续审冻结

精确入口见 `ts-bind/hot24/semantic-continuation/`，freeze `70060c07b477a3b8be245216819e18208e6427e3d78c0379689a04376a3ff7a2`。新增读取边界18例、元数据恢复14例均首次通过；四路静审无剩余阻断，未执行真实续审。只继续原 oracle、4个Native控制审计、252个TS观察和全局排程；恢复已闭合Source/8ELF/3472命令成员/288KV/540数值。原两次失败、36个未执行槽、原门和反面全部保留。先公开并原生fetch同树，再一次执行；此准备不构成采用结论。
