# PR #158 · 会话 G 续研检查点

更新时间：2026-12-11T15:23:48.854163+00:00

## 精确状态

- main：`6b95449d493b72690265a5ec23ec0c7dcad1bf8e`。PR #158：`ff77e624151ad976ce7ef4440fe2a95b3e96c507`，open/draft，G不合并、不另开PR。
- 旧算法因果基线：`3207c15d75d926846fde6d3e368d4de81a4dca3d`；旧完整构建/性能合同Rust1.100.0，O3/LTO-off/debug0/CGU128。不能等同默认ThinLTO性能。
- A最新回复：组合`5e8c32034265a12b35a156f99495fdf901088594`仅对1428关闭态测试修订；G成果只接TopK概率缓存`6f3e7a0807aafeb78c6c3f14b57a4218d0695649`。其他算法与原NativeTS成本转移链未采用。
- G产品续研分支：`research/pr158-session-g-resume-20261211`，`8c6b5d27d3cb7fa3b68932164bafcab8c4f77fe6`，tree`512528bc25c95f662600076114606fc2fe125a53`。只修32c41db packed候选单行fmt及清单，算法不变。CI48810868982已success：correctness与ThinLTO release实际成功，两个PR-only job skipped；server lib168过/1既有ignore，TCP65过，25个Native相关不同测试逐名通过。旧48787698656的fmt失败及release成功分别保留。
- G研究分支：`research/pr158-session-g-packed-study-20261211`，`c847e20f48c6efda07362f6c823f10a352cf8e9f`，tree`dfa4907ceafbcbce01760807b0b113944e572e89`，原生Git独立worktree；full10格+mixed-v1两格、真实v1/legacy/off28观察已前瞻冻结，已于15:24 UTC实际持统一heavy.lock运行。父版和候选完整构建已完成，正在准备legacy/off兼容节点；没有性能结论。
- G本次结果分支：`research/pr158-session-g-resume-results-20261211`，从bceb59f2结果树追加简洁结果；本文件所在提交标识当前结果版本。

## 继承的结论

| 项目 | 当前判断 | 证据与真正断点 |
|---|---|---|
| TopK概率缓存6f3 | 已交A组合验证 | 旧完整复测48772292795中28有效AB无越门退化，2个Sync KV AA未决；不乘其他算法倍率 |
| HLL e87 / restored ba452 | HOLD | 48781112904已经success，33AA/27AB，6Sync格AA未决。恢复decoder仍有Commands Write refresh约0.8705×吞吐/1.1488×CPU；完整离线复核已完成，详见hll-topk |
| TopK旧exact-zero / endpoints4540 | HOLD | 48782200838已经success，36AA/33AB，3AA未决。新端点Native Memory small collision约0.9135×吞吐/1.0947×CPU；完整离线复核已完成，详见hll-topk |
| TWA流式积分5f4 | HOLD | 48772292795：30AA/30AB、528行、192逐测量重开+12ACK。吞吐/CPU/P99未越门，Commands Memory三格PSS反面详见twa-capacity |
| 精确编码容量8c10 | HOLD | 同run：30AA/23AB、472行、152重开+12ACK。7AA未决，Native普通KV GET/SET PSS四对均增，详见twa-capacity |
| Gorilla word I/O c7f | 拒绝 | 旧规则读取吞吐0.76953×/CPU1.29951×，不再重复研究该候选 |
| NativeTS v1 6d3 | 正确性成立，性能目标未过 | 原实际互操作13/13、Write/Sync开放桶ACK恢复；regular raw shard响应8795→33058B，是明确带宽成本转移 |
| NativeTS v2 packed32c/8c6 | 待测试与实际性能验收 | 只操作timestamp/f64 bits，保留raw/v1/legacy与展开预算；双遍历和混合v1额外连接必须计入 |

## 本次收口证据

`twa-capacity/README.md`、`twa-capacity-closeout.json`及三份标准库复核脚本：合计32,406项检查通过。原数据只引用CI artifact，不重复上传原ZIP。完整临时复算在执行目录，不作为唯一证据来源。

| artifact | run | bytes | SHA256 |
|---|---|---:|---|
|16520313211 TWA|48772292795|5930638|c54cc65c9d8e6ba8134a735078f2ba4b59a97404961c2e589fbe0c5545d3cc38|
|16520353985 capacity|48772292795|5224654|3a0c7d54ee7e595194650fa1195e808dc9f23c1ceaf9b727d1786f486a26ec34|
|16522572602 HLL restored|48781112904|7764588|c66b296e1b645b000eed740d4bae3fed3a04ad48aa989b7436eb8d038f850f03|
|16523641841 TopK endpoints|48782200838|7088407|1caff1031d57a3d32db9c8f1593eaa9cf801fbf1e5540eb3c12ab00e79a32a09|

## 执行与协作约束

当前原生clone位于`/workspace/scratch/024e410a9d99/nazo-state-g`，研究/结果各独立worktree；精确Rust1.100.0工具链与全部153锁定依赖已可用。原生Git读可用、push缺凭据；发布只通过授权GitHub连接器工具间直接UTF-8差异，远端tree须等于本地tree，再原生fetch回读。不经模型中转源归档或二进制。

本机使用当前挂载`/workspace/scratch/pr158-coordination/heavy.lock`原inode排他；不与其他会话构建/服务/采样并行。现有已完成云端研究只离线复核，不重跑。Shared EngineSource/View/runtime/owner由A负责，F拓扑修复仅继承，不改共同锁序。

## 下一步

1. HLL/TopK完整复核已保存：41,250检查、1,368行及直方图、480测量重开+24独立ACK控制。两候选有有效退化，保持隔离；不重跑旧面板。
2. 收取8c6精确CI，保留失败/skip。
3. 前瞻冻结6d3→8c6协议面板：原8格，短raw/低相关bits、新→v1连接成本、真实legacy/off互操作；源码与features/ELF身份门实际执行。
4. 持同机排他锁，串行构建与实际AA/AB；原始日志/数据保留外部文件，结果按新证据独立提交。
5. TWA/容量内存仅有进程观测，不猜测堆、代码页或噪声归因；不重复全60格。

## 无TS请求时的内存归因边界

TWA/容量五个内存反面40次运行中，RSS/peak RSS计时前后40/40不变，PSS39/40不变、一次+2KiB；差额在setup+4轮warmup之后的ready时已存在，不是计时循环中新增长。原包没有smaps分项或ELF本体，不能归因匿名堆、代码页或共享比例。KV计划只DEL/SET/GET，无TS、TopK或HLL请求；但完整Commands构造器双方均建立原有空TS协调对象，两候选没有修改该构造器。详见twa-capacity新增两个小文件。

## 活跃执行断点（2026-12-11T15:39:02.599121+00:00）

主协议控制器在本机exec session39296运行，输出`/workspace/scratch/024e410a9d99/g-packed-study-results`，完整console在同层g-packed-study.console.log；root result.complete=false时不能视为实验通过。保持heavy.lock(device65040/inode149832)原文件，整个构建/服务/采样串行。不要重跑已完成父/候选构建。源码因果对象6d3→8c6、研究c847精确固定。

`packed-controls/`已前瞻冻结18格Native/Commands×Memory/Write/Sync×KV GET/KV SET/local TS，16个轻量preflight通过但没有产品测量；复用主实验同一实际ELF，不重建。原shared driver SHA1068完全匹配cf95的source-v1 runner，保持原build manifest，主面板完成且无failure后取得同一锁执行。

HLL另有新的独立源码研究正在实现：从编码run直接建立64桶直方图并精确canonical输出，目标去掉真实sparse cache miss展开16384寄存器的非必要成本。原3207为父，branch research/pr158-session-g-hll-stream-20261211；尚无可用生产提交、编译或实验结论。新33格研究脚本另在hll-stream-study分支准备，candidate SHA未冻结前禁止运行。旧e87/ba452反例已经结案，不会被新结果覆盖。
