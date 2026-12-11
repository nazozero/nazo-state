# 会话 B — 独立 Head::position 最终研究证据

**结论：暂缓整体集成 `030bf898`。** 直接 `9282 → 030bf898` 的真实结果包含嵌入式局部收益，也包含普通控制和 TCP 回退。22 个 TCP case 的吞吐中位比全部低于 1、服务端 CPU 中位比全部高于 1；Native SET、mixed50 六对均吞吐降低、CPU 增加。126 个 AA 中位筛查全部合格，另有 19 个单 pair-metric 越界观察，全部保留。

归档前实际时钟观测：2026-12-11 13:34:55 UTC / 2026-12-11 21:34:55 Asia/Shanghai（clock 工具）；这是证据准备时间，不是性能运行时间。完整 42 case、全部原始配对、反面、内存、正确性与独立复核见下附两份冻结全文和归档原文件。

## 身份和范围

| 项目 | 精确身份 |
|---|---|
| Run / job / artifact | [48787437394](https://github.com/nazozero/nazo-state/actions/runs/48787437394) / 149991348449 / 16524812759 |
| 研究 commit / tree | `e6f3e7f0ed9d52bd3ac093f03494e34718d4bd0f` / `96a71dcd55e97ac668edd8dbee8fcb6299ae2a2f` |
| Baseline commit / tree | `9282c53e288455277cdcaee80ec9246690f9c3bf` / `314b4dba5aea00605f5f5cb8b1f57aa0572b0999` |
| Candidate commit / tree | `030bf898872f7a13059aa744416d4c419a1af903` / `9eaae57fa776248a78718111c731334860275876` |
| Candidate sole parent | 精确 baseline `9282c53e288455277cdcaee80ec9246690f9c3bf` |
| 产品变更 | 仅 Head::position 函数体与其 source manifest 项；不含 skip/read/TTL/inline/skip_many 链 |
| 本轮 | 42 performance case、840 performance cells + 12 allocation cells = 852 cells；17 summaries、3 correctness、2 durable correctness reopens |

性能 cell 为 800 ms、allocation 为 200 ms，AA4/AB6。Native batch1，TCP P16；42 个 case 的 AA 均实际 2AB/2BA、AB 均 3AB/3BA。全部目标时长满足，没有 cap 命中或少于 100 样本。17/17 summary 完全复算一致，0 integrity errors。独立算术 15,513 项检查、额外 barrier/memory 4,886 项检查及窄身份核验均无 mismatch。

六轮累计为 6,174 cells = 6,100 performance + 74 allocation、101 summaries、30 correctness，仅作已完成工作量账目。不同研究、机器或因果基线没有混成统计池；取消的 expiry-early 计划未计入。本包只保存最后 position 的 852 cells，不将旧阶段中位比相乘，不将 Native 收益称为 TCP 全链路收益。

## 原样内容与成员验证

本包含全部 **1,620 个原始 text-artifact 文件（42,665,929 B）**、最终 analysis 的 **8 个文件**、完整独立检查及身份、v4/v3 与白名单审查、源码/计划/发布证据、最新 hunk 集成审查和已有产品 CI 入口。共 **1,670 个 payload + 1 个 SHA256-MANIFEST.json**，无最后 handoff 文档，以免链接循环。

逐成员 manifest 覆盖所有 payload 的原字节数和 SHA256；manifest 自身 hash、归档 hash/Git blob 由 evidence-index.json 绑定。压缩是单进程 XZ preset4/CRC64、nice19；生成后只进行一次完整流式解包校验，全部 1,671 成员匹配，无重复或额外成员，已消费至 XZ footer。没有复制第二棵 raw 树。打包前后，所有 raw 精确匹配首次 v4 input inventory，全部其他收录输入也逐字不变。

原 ZIP 7,533,085 B，SHA256 `70f2717fc0d6d91de466c650a48b862114591e74332a3558ec69ea0ef6cf1080`；仅记录身份，不包含其正文。ELF/依赖及原 artifact 未提供的完整产品源码正文均未伪造。原 receipt 128 个正文可核、284 个 artifact 内目标正文缺失、2 个 artifact 外目标正文缺失，限制保留；412 Native 与440 TCP cell 的 ELF/hash 核对是记录、receipt、head/tree 的一致性检查，不是重新 hash 缺席的可执行体。

## 收益、反例与计量边界

Native 普通 range/front/back/middle 八格 T 中位改善约 1.37%–3.80%，queue 约 +2.17%。GET T=0.99650486、SET T=0.99333668、mixed50 T=0.98427270；对应 CPU 分别 1.00351905、1.00669890、1.01597927。SET/mixed 六对全部 T/CPU 不利且 AA 合格；GET P99 六对不利。queue P99 中位改善，但一对升至 1.96818811，仍保留。

TCP Memory front-k128 T=0.94728456、CPU=1.04446362；普通 range-k128 的 Memory/Write/Sync T=0.98054285/0.97771070/0.98627966，CPU=1.02268912/1.02869608/1.01685867，均六对 T/CPU 不利。所有22 TCP case 的 T 中位<1、CPU>1；并非每个 P99 或每个 pair 都恶化，完整方向在报告中。代码布局/调度等根因未被独立定位，不擅自用猜测抹去反面。

Native RSS 为120个AB配对、240cell：before86低/33高/1同，after87低/32高/1同；配对差中位−92/−104KiB，但两arm中位差均仅−28KiB，不能混称。GET/SET/mixed after配对差中位+2/+48/+22KiB。22 TCP case 的 RSS/PSS 中位比各18升、4降，完整132对的before/after/growth保留。不宣称RSS普遍下降或对象内存已减少。

六项allocation的计数和请求字节均不变；两项wrapped512KiB诊断仍为3次/524416B和4次/524440B。零realloc分母ratio为null。此候选没有继承skip链避免复制大值的收益。

固定构建Rust/Cargo1.100.0、O3/LTOoff/debug0/CGU128/jobs2，features与原计划一致。Native P99是完整batch1 API周期（含校验/析构）直方图上界；TCP是闭环P16整批往返与字节核验，不能称单命令、开放负载或饱和P99。Native不导出完整bins；TCP全部440真实histogram经过独立分位核对。

Native CPU包含整个process与driver；TCP CPU是live ready/finished barriers中的server process差，边界开销仍在，客户端Rust和Python adapter CPU独立记录。barrier多出0.950390–1.725143ms（中位1.128302ms）未扣除。P99、吞吐、CPU没有转移到未声明的计时外工作。

Memory/Write/Sync correctness分别573/658/658个观察通过，RESP2/3及完整状态检查保留；Write/Sync各一次ACK后SIGKILL/reopen。另120个durable performance cell reopen=true，计时部分是读取，恢复涉及setup，不能外推持续写吞吐或掉电保证。LTRIM仅正确性覆盖；TCP public内容核验不是物理ring字节直读。AA是漂移筛查，不是置信区间，没有AA扣除、删cell或自动采纳。

## 源码、CI与复现入口

| 归档位置 | 内容 |
|---|---|
| raw/ | 原始 remote-position-48787437394 全部1620文件 |
| analysis/ | 完整analysis-position-v4八文件，含findings.md与detail.json |
| analyze_session_b_artifact_v4.py、v3.py | 冻结v4和可复现v3基底；输出schema仍v2 |
| analyzer-v4-review-v1/、analyzer-v4-root-review-v1.json | 作者/根审查，另有position-independent-analyzer-v4-review-v1.json |
| position-independent-*、check_skip_batch_independently_v2.py | 全部独立脚本、身份常量差分、基底、原始复算、barrier/memory、完整报告与展示首错 |
| ring-position-source-v1/、ring-position-audit-v1.md、ring-position-publish-packet.json | 源码一般等价证明、7调用域、overflow/%0边界、产品发布身份 |
| ring-position-integration-review-v1.md/json | 最新main/PR/A集成树hunk审查，含初次本地缺对象诊断纠正与HOLD |
| position-study-plan-v1/、position-study-publish-packet.json | 真实plan、配置与独立审查、原静态首错、发布身份 |
| position-run-metadata/、position-acquisition.json | 实际run/job/clock、ZIP摘要/CRC/安全提取记录 |
| ci-entry/README.md、ci-entry/evidence-index.json | 已独立发布的exact产品CI入口；CI归档正文保持在原发布目录 |

产品CI是[48785348367](https://github.com/nazozero/nazo-state/actions/runs/48785348367)，两个实际job成功、两个条件job skipped，不能把后者算通过。完整CI包已发布在证据commit `9713dfdbf3691c077b659696eab3442080ce060a` 的 [ci-ring-position](https://github.com/nazozero/nazo-state/tree/9713dfdbf3691c077b659696eab3442080ce060a/research/pr158-session-b/20261211/ci-ring-position)；archive SHA256 `db4484d395373c53b25505eec228a6af0ff659f7db49a424e982f6d4cee07dc8`。其README/index原样入包作入口，本包未嵌入另一份CI tar。CI入口中历史相对路径继续指向该独立CI包。源码hunk无冲突和CI通过均未改变性能HOLD，也不代表A最终能力组合已验证。

解压后的离线正式复算命令：

```sh
python3 analyze_session_b_artifact_v4.py raw --output new-analysis-directory
```

不执行产品、服务、构建或性能测量。独立算术checker也接受raw/output参数；barrier/report辅助脚本保留当时绝对路径，用于审计出处，未冒称任意目录直接可运行。原报告的remote-position路径对应raw/、analysis-position-v4对应analysis/，其他文件保留basename/目录。历史绝对路径未重写。

正式v4与独立checker均首次成功。一次事后控制台展示猜错TCP RSS键造成KeyError，已单独保存；只修显示字段，没有改原始/分析/阈值，不当作产品失败。全部不利记录仍在。本包不证明main全部回退消除、跨竞品领先、默认release profile同样收益或RSS普遍下降。

以下findings和独立review按最终冻结正文原样附录；归档也保留两份独立原文件。

---

# 会话 B：独立 Head::position 真实实验结果

实际记录：2026-12-11 13:29:26 UTC / 21:29:26 Asia/Shanghai（clock 工具观测）。

**采用建议：暂缓精确候选 `030bf898872f7a13059aa744416d4c419a1af903`。** Native 普通 range/index 有小幅收益，但全部22个TCP case的吞吐中位下降、server CPU中位上升，Native GET/SET/mixed控制也存在负面。126/126个AA中位检查通过不能把这些反面变成全链路收益。

本轮是 **9282→030bf898 的独立位置算术比较**，candidate唯一父提交就是9282，未包含skip、inline、skip_many、read、owned或TTL后继链。源码保留原加法和通用余数fallback、所有记录校验、复制与分配；六个独立allocation诊断也完全同计数/字节。不能把本轮收益归因于消除Cow或跳过大值复制，亦不能将其他runner的结果混入。

## 1. 实验身份与完整性

| 项目 | 核实身份 / 结果 |
|---|---|
| Run / job / artifact | 48787437394 / 149991348449 / 16524812759 |
| 研究 commit / tree | `e6f3e7f0ed9d52bd3ac093f03494e34718d4bd0f` / `96a71dcd55e97ac668edd8dbee8fcb6299ae2a2f` |
| Baseline commit / tree | `9282c53e288455277cdcaee80ec9246690f9c3bf` / `314b4dba5aea00605f5f5cb8b1f57aa0572b0999` |
| Candidate commit / tree | `030bf898872f7a13059aa744416d4c419a1af903` / `9eaae57fa776248a78718111c731334860275876` |
| 原ZIP | 7,533,085B；SHA256 `70f2717fc0d6d91de466c650a48b862114591e74332a3558ec69ea0ef6cf1080` |
| 原raw | 1,620文件，42,665,929B |
| 完整正式复算 | 冻结v4首次852/852 cells、17/17 complete panels、17/17 summaries一致、0 integrity errors |
| 独立复核 | 首次15,513 checks、0 error；本报告再核398项metric记录及1,918项pair记录全部逐值一致，120个Native RSS配对对象一致 |

范围是42性能case、840性能cell（Native400 / TCP440），另6个allocation case的12cell。性能AA4/AB6均800ms，allocation每格一对200ms；seed158，AA2AB/2BA、AB3AB/3BA。Rust1.100、O3、LTO off、debug0、CGU128、jobs2，七个payload字节继承first/read/followup/batch的LEGACY harness，不混TTL替换driver。

本文T/CPU/P99/RSS比值均为candidate/parent的逐对比值中位，不是两arm中位相除。T高为改善，CPU/P99低为改善；一轮固定profile结果不等于重复运行置信度或默认release构建的性能证明。

## 2. Native目标收益与端到端反例

Native普通range k8/k128的T=1.01369414/1.02178485；front/back四格为1.01546111–1.02226608，middle k8/k128为1.03243723/1.03798286。CPU中位同向降低，普通8格中6格为6/6同向，range128和middle128为5/6。queue8 T=1.02174285、CPU=0.97872358。

大wrapped值路径仍包含原复制/分配，Native八格T介于0.99612739–1.00842653，方向混合。没有此前skip链的数倍收益；这些原必要成本与对照值不能被省略。

| Native控制 | T | CPU | P99 | T降/CPU升/P99升（各6对） |
|---|---:|---:|---:|---|
| get-k64-large32768 | 0.99650486 | 1.00351905 | 1.04955446 | 5/5/6 |
| set-k64-large32768 | 0.99333668 | 1.00669890 | 1.12461180 | 6/6/5 |
| mixed50-k64-large32768 | 0.98427270 | 1.01597927 | 1.04524887 | 6/6/5 |

**TCP 22格的T中位全部低于1，server CPU中位全部高于1。** 三种模式的普通range128均T降/CPU升6/6，Memory front128的吞吐中位回退约5.27%，不是只剩Native微小控制差异。P99有18格中位升、4格降，不能把所有P99都写成退化。

| 关键TCP case | T | CPU | P99 | T降/CPU升/P99升（各6对） |
|---|---:|---:|---:|---|
| memory / list_range-k128 | 0.98054285 | 1.02268912 | 1.00370108 | 6/6/5 |
| memory / lindex_front-k128 | 0.94728456 | 1.04446362 | 1.03766106 | 6/6/5 |
| write / list_range-k128 | 0.97771070 | 1.02869608 | 1.02755900 | 6/6/6 |
| sync / list_range-k128 | 0.98627966 | 1.01685867 | 1.01451783 | 6/6/5 |

当前证据支持hold该精确head。Native/TCP分化的原因未被定位，不能仅从更少的源码余数表达式推断生成代码收益，也不能猜定为代码布局、分支预测或环境漂移。产品CI通过与数学等价性证明保持独立，不替代性能取舍；本结果也不否定baseline已具备的pop成果。

## 3. 全部AA、时长、样本与P99边界

**126/126项预声明AA中位检查合格，0项AA门失败。** 吞吐/CPU界限仍[0.95,1.05]，P99[0.85,1.15]；没有AA扣除、阈值改写或删cell。19项单pair-metric落在同一区间之外，仅用于描述波动，不改成19项新门失败；完整列表见第8节与detail.json。

例如Native range128 AA block0的T=0.93022060、CPU=1.07500359、P99=1.77977011；TCP Memory right-k8/32KiB AA block3的T=0.84426542、CPU=1.14706657、P99=1.20787983。这些原始波动仍保留，AA中位通过不代表噪声被消除或统计显著性已经建立。

| 计量组 | Cells | 样本范围 | elapsed ns范围 |
|---|---:|---:|---:|
| native / aa | 160 | 52717–5318470 | 800000054–800016235 |
| native / ab | 240 | 52191–5310182 | 800000050–800014300 |
| native / allocation | 12 | 13186–958424 | 200000065–200008569 |
| tcp / aa | 176 | 2547–19025 | 800000055–800246688 |
| tcp / ab | 264 | 2575–19831 | 800000295–800274178 |

全部840性能cell达到800ms、12allocation达到200ms；cap、duration unmet、少于100样本、P99 resolution-limited均为0。记录的steal delta也全为0，但这不是没有其他噪声的证明。

**P99分开解释：** Native为batch1完整API周期的histogram上界；queue等周期可能含多条命令。TCP为P16完整闭环批交换及响应字节核验上界，本轮list读每批16条命令，不能除以16后当单命令P99，也不是open-loop尾延迟。独立checker核对TCP真实histogram P50/P99和live-barrier server CPU；Native未导出完整bins，只能核对原分位字段/bucket/配对比，不能声称从全部Native bins重新生成P99。

## 4. Native及TCP进程内存

Native20个case的after RSS中位比17格下降、3格上升（GET/SET/mixed）。120个AB配对中before为86低/33高/1同，after为87低/32高/1同；配对差中位为−92/−104KiB。parent/candidate arm总体中位为before4954/4926、after4956/4928KiB，两个arm中位相减均−28KiB，不能混作配对差中位。

下表P/C是各arm观测中位；增长先对每cell做after−before再取中位，最后列为每对candidate−parent的中位。许多差额在正式计时前已存在。

| Native case | before P/C KiB | after P/C KiB | 每cell增长 P/C KiB | after配对差中位 KiB |
|---|---:|---:|---:|---:|
| range-k8-large32768 | 4922/4796 | 4932/4800 | 4/4 | -106 |
| range-k128-large32768 | 4880/4794 | 4904/4794 | 24/0 | -122 |
| lindex-front-k8-large32768 | 4844/4820 | 4848/4824 | 4/4 | -46 |
| lindex-front-k128-large32768 | 4890/4796 | 4890/4796 | 0/0 | -46 |
| lindex-back-k8-large32768 | 4836/4786 | 4840/4790 | 4/4 | -50 |
| lindex-back-k128-large32768 | 4838/4794 | 4862/4794 | 0/0 | -62 |
| lindex-middle-k8-large32768 | 4876/4766 | 4902/4770 | 4/4 | -122 |
| lindex-middle-k128-large32768 | 4908/4820 | 4908/4820 | 0/0 | -84 |
| range-skip-left-k8-large32768 | 5226/5038 | 5250/5038 | 0/0 | -194 |
| range-skip-left-k8-large524288 | 8102/7836 | 8102/7836 | 0/0 | -244 |
| range-skip-left-k128-large32768 | 5292/5118 | 5316/5118 | 0/0 | -106 |
| range-skip-left-k128-large524288 | 8106/7912 | 8106/7912 | 0/0 | -150 |
| range-skip-right-k8-large32768 | 5244/5056 | 5290/5056 | 0/0 | -188 |
| range-skip-right-k8-large524288 | 8138/7892 | 8138/7892 | 0/0 | -214 |
| range-skip-right-k128-large32768 | 5312/5064 | 5336/5064 | 0/0 | -250 |
| range-skip-right-k128-large524288 | 8040/7864 | 8040/7864 | 0/0 | -214 |
| queue8-k8-large32768 | 5056/4832 | 5060/4836 | 4/4 | -170 |
| get-k64-large32768 | 4580/4608 | 4580/4608 | 0/0 | 2 |
| set-k64-large32768 | 4512/4528 | 4514/4528 | 2/0 | 48 |
| mixed50-k64-large32768 | 4542/4538 | 4542/4538 | 4/0 | 22 |

GET/SET/mixed的after配对差中位分别+2/+48/+22KiB，after比中位为1.00043668/1.01071429/1.00481702。不能用其余17格较低RSS抹去这三格。完整120对数据，包括32个after更高、1个相等配对，均在detail.json；未只保留改善配对。

TCP22格after RSS中位比18升4降，范围0.99490861–1.01850399。下表同样保留before/after及每cell增长的arm中位；RSS/PSS每对原值、差额、比值和全部统计在detail.json。

| TCP mode / case | RSS before P/C KiB | RSS after P/C KiB | RSS增长 P/C KiB | PSS after P/C KiB |
|---|---:|---:|---:|---:|
| memory / list_range-k8 | 15284/15514 | 15506/15644 | 218/128 | 13600.5/13730.5 |
| memory / list_range-k128 | 15380/15582 | 15574/15742 | 192/192 | 13670.5/13842 |
| memory / list_skip_left-k8-large32768 | 15868/15882 | 15986/16010 | 128/128 | 14095.5/14084 |
| memory / list_skip_left-k8-large524288 | 18140/18096 | 18268/18224 | 128/128 | 16369.5/16324.5 |
| memory / list_skip_left-k128-large32768 | 16090/15954 | 16218/16082 | 128/128 | 14324/14191.5 |
| memory / list_skip_left-k128-large524288 | 18390/18394 | 18518/18522 | 128/128 | 16614.5/16618.5 |
| memory / list_skip_right-k8-large32768 | 15876/15884 | 16004/16012 | 128/128 | 14115.5/14086 |
| memory / list_skip_right-k8-large524288 | 18058/18312 | 18186/18440 | 128/128 | 16282.5/16540.5 |
| memory / list_skip_right-k128-large32768 | 15964/16054 | 16092/16182 | 128/128 | 14164.5/14267.5 |
| memory / list_skip_right-k128-large524288 | 18436/18370 | 18564/18498 | 128/128 | 16666.5/16570.5 |
| memory / lindex_front-k8 | 15388/15480 | 15584/15690 | 250/256 | 13673/13790 |
| memory / lindex_front-k128 | 15370/15488 | 15530/15682 | 192/224 | 13624.5/13790 |
| memory / lindex_back-k8 | 15212/15346 | 15372/15528 | 128/128 | 13452/13638 |
| memory / lindex_back-k128 | 15312/15570 | 15504/15752 | 192/192 | 13579/13841 |
| memory / lindex_middle-k8 | 15234/15350 | 15394/15504 | 180/128 | 13490.5/13608 |
| memory / lindex_middle-k128 | 15142/15446 | 15356/15620 | 192/224 | 13475/13714.5 |
| write / list_range-k128 | 16696/16816 | 16824/16944 | 128/128 | 14914.5/15038.5 |
| write / lindex_front-k128 | 16732/16798 | 16860/16926 | 128/128 | 14958.5/15015 |
| write / lindex_back-k128 | 16722/16676 | 16850/16804 | 128/128 | 14937.5/14900.5 |
| sync / list_range-k128 | 16906/16918 | 17034/17046 | 128/128 | 15144/15148 |
| sync / lindex_front-k128 | 16956/16912 | 17084/17040 | 128/128 | 15165.5/15153.5 |
| sync / lindex_back-k128 | 16940/16996 | 17068/17124 | 128/128 | 15170.5/15245.5 |

RSS/PSS是整个进程驻留量，不是每行内存或复制字节。没有ELF分项/smaps证据可给这些差额确定归因，不跨runner、基线或阶段证明此前任何RSS反面已修复。

## 5. 分配、复制与持久化正确性

**六格allocation诊断的alloc/realloc/requested bytes全部不变。** 每格仅一对200ms，耗时不混入性能。

| Allocation case | alloc calls/周期 P→C | requested bytes/周期 P→C |
|---|---:|---:|
| range-k128-large32768 | 2→2 | 128→128 |
| lindex-middle-k128-large32768 | 3→3 | 152→152 |
| lindex-front-k8-large32768 | 2→2 | 128→128 |
| lindex-back-k8-large32768 | 3→3 | 152→152 |
| range-skip-left-k128-large524288 | 3→3 | 524416→524416 |
| lindex-skip-right-k128-large524288 | 4→4 | 524440→524440 |

realloc双方均0，ratio保持null；不能伪造为1。512KiB skip-left和skip-right诊断仍分别请求524,416/524,440B，原wrapped值临时复制保留；候选没有引入skip_many或Cow所有权转移。普通case的large32768后缀是原catalog参数，不表示返回32KiB值。

三份candidate correctness均passed、RESP2/3和final_state_verified=true：Memory573、Write658、Sync658，共1,889个协议观察，其中两份ACK后SIGKILL/reopen。另120个durable性能cell也reopen=true（AA48/AB72）。这些计时操作是读取，持久化检查覆盖setup恢复；不能称持续写吞吐或掉电实验，LTRIM只有正确性覆盖。

440个TCP性能cell均使用Rust wire并逐响应字节校验；Python correctness与这些性能测量分开。TCP native_raw_bytes_verified和physical_wrap_verified仍全部false，公共内容、DUMP、绝对TTL/no-evict核验不能称为直接读取物理ring编码。

## 6. 全部42个AB case：中位、范围和方向

每个T/CPU/P99栏格式为“六对ratio中位 [最小,最大]”；中位保留8位、范围6位，全部精确浮点数及每对parent/candidate原值见detail.json和pairs.csv。负向计数依次为T下降/CPU上升/P99上升，每项共6对，等值不算正或负。全部case的三项AA中位合格。RSS为after配对比中位。

### position-native-list-ab

| Case | T [min,max] | CPU [min,max] | P99 [min,max] | 负向对数T/CPU/P99 | RSS |
|---|---:|---:|---:|---|---:|
| range-k8-large32768 | 1.01369414 [1.007941, 1.038942] | 0.98646936 [0.962511, 0.992094] | 0.93877165 [0.629630, 0.956710] | 0/0/0 | 0.97850276 |
| range-k128-large32768 | 1.02178485 [0.959920, 1.038544] | 0.97872100 [0.962903, 1.041722] | 0.98197833 [0.957124, 1.030549] | 1/1/1 | 0.97502149 |
| lindex-front-k8-large32768 | 1.01546111 [1.012772, 1.126571] | 0.98478031 [0.887627, 0.987389] | 0.85259408 [0.755000, 0.937500] | 0/0/0 | 0.99050372 |
| lindex-front-k128-large32768 | 1.02171321 [1.009718, 1.032629] | 0.97875996 [0.968414, 0.990367] | 0.82456140 [0.794737, 0.888235] | 0/0/0 | 0.99048759 |
| lindex-back-k8-large32768 | 1.01635485 [1.010922, 1.308834] | 0.98390459 [0.767081, 0.989207] | 0.91306175 [0.537367, 0.937888] | 0/0/0 | 0.98965095 |
| lindex-back-k128-large32768 | 1.02226608 [1.019509, 1.025395] | 0.97858569 [0.975604, 0.980866] | 0.91306175 [0.875776, 0.937888] | 0/0/0 | 0.98732391 |
| lindex-middle-k8-large32768 | 1.03243723 [1.020200, 1.059215] | 0.96856788 [0.944109, 0.980204] | 0.95816733 [0.857651, 1.000000] | 0/0/0 | 0.97512986 |
| lindex-middle-k128-large32768 | 1.03798286 [0.883510, 1.040708] | 0.96341259 [0.960841, 1.131874] | 0.96294581 [0.658138, 1.296434] | 1/1/1 | 0.98287241 |
| range-skip-left-k8-large32768 | 1.00078926 [0.998284, 1.002661] | 0.99925631 [0.997302, 1.001738] | 1.00000000 [0.986885, 1.222951] | 3/3/2 | 0.96277952 |
| range-skip-left-k8-large524288 | 0.99899205 [0.992430, 1.003317] | 1.00105010 [0.996649, 1.007624] | 1.00000000 [0.994318, 1.005650] | 4/4/1 | 0.96975015 |
| range-skip-left-k128-large32768 | 1.00600168 [0.994526, 1.019395] | 0.99406665 [0.986085, 1.005514] | 0.98303287 [0.825022, 1.008556] | 1/1/1 | 0.97994427 |
| range-skip-left-k128-large524288 | 1.00842653 [0.986831, 1.039436] | 0.99164585 [0.962093, 1.013365] | 1.00000000 [0.880378, 1.005435] | 2/2/2 | 0.98153653 |
| range-skip-right-k8-large32768 | 0.99612739 [0.976902, 1.011753] | 1.00387058 [0.988395, 1.023610] | 1.01530055 [1.000000, 1.467760] | 5/5/4 | 0.96476638 |
| range-skip-right-k8-large524288 | 0.99842929 [0.990772, 1.013965] | 1.00155402 [0.986219, 1.009341] | 1.00000000 [0.994382, 1.016950] | 4/4/2 | 0.97360824 |
| range-skip-right-k128-large32768 | 0.99696181 [0.989376, 1.008142] | 1.00306049 [0.991933, 1.010745] | 1.00418848 [1.000000, 1.286604] | 4/4/3 | 0.95302183 |
| range-skip-right-k128-large524288 | 0.99907962 [0.981441, 1.010300] | 1.00090587 [0.989820, 1.018855] | 1.00271751 [0.973821, 1.010929] | 4/4/3 | 0.97362755 |

### position-native-control-ab

| Case | T [min,max] | CPU [min,max] | P99 [min,max] | 负向对数T/CPU/P99 | RSS |
|---|---:|---:|---:|---|---:|
| queue8-k8-large32768 | 1.02174285 [0.993137, 1.024557] | 0.97872358 [0.976028, 1.006921] | 0.97913562 [0.970194, 1.968188] | 1/1/1 | 0.96677624 |
| get-k64-large32768 | 0.99650486 [0.962515, 1.002546] | 1.00351905 [0.997477, 1.038937] | 1.04955446 [1.010000, 1.100000] | 5/5/6 | 1.00043668 |
| set-k64-large32768 | 0.99333668 [0.977892, 0.999381] | 1.00669890 [1.000626, 1.022576] | 1.12461180 [0.889503, 1.264901] | 6/6/5 | 1.01071429 |
| mixed50-k64-large32768 | 0.98427270 [0.959257, 0.997239] | 1.01597927 [1.002766, 1.042476] | 1.04524887 [1.000000, 1.135747] | 6/6/5 | 1.00481702 |

### position-tcp-memory-list-ab

| Case | T [min,max] | CPU [min,max] | P99 [min,max] | 负向对数T/CPU/P99 | RSS |
|---|---:|---:|---:|---|---:|
| list_range-k8 | 0.98577046 [0.967221, 1.002780] | 1.01653228 [1.003280, 1.031285] | 1.01346044 [0.991978, 1.041122] | 5/6/4 | 1.00319399 |
| list_range-k128 | 0.98054285 [0.968367, 0.994331] | 1.02268912 [1.016119, 1.030931] | 1.00370108 [0.975624, 1.044487] | 6/6/5 | 1.01013556 |
| list_skip_left-k8-large32768 | 0.97337315 [0.964793, 0.994411] | 1.02827051 [1.008214, 1.038877] | 1.01949048 [0.989637, 1.033009] | 6/6/5 | 1.00495303 |
| list_skip_left-k8-large524288 | 0.99209935 [0.960922, 1.001618] | 1.00674538 [1.001684, 1.068305] | 0.98033850 [0.797018, 1.081746] | 4/6/3 | 0.99549192 |
| list_skip_left-k128-large32768 | 0.97870558 [0.968483, 0.990710] | 1.02467726 [1.008855, 1.027769] | 1.01791648 [1.000000, 1.025317] | 6/6/5 | 0.99828528 |
| list_skip_left-k128-large524288 | 0.99715303 [0.981444, 0.999207] | 1.00464731 [1.000481, 1.016278] | 1.00168387 [0.928310, 1.145239] | 6/6/3 | 1.00182856 |
| list_skip_right-k8-large32768 | 0.98437660 [0.970327, 0.996056] | 1.01952862 [1.013169, 1.028351] | 1.01446034 [0.993253, 1.020865] | 6/6/4 | 1.00771674 |
| list_skip_right-k8-large524288 | 0.99306583 [0.914171, 0.999886] | 1.00704083 [0.999304, 1.037469] | 1.02283221 [0.862259, 1.277606] | 6/4/3 | 1.00944054 |
| list_skip_right-k128-large32768 | 0.98397692 [0.970133, 1.004455] | 1.01794427 [1.001677, 1.030878] | 1.01407646 [0.982040, 1.037908] | 4/6/4 | 1.00372004 |
| list_skip_right-k128-large524288 | 0.99150021 [0.982893, 1.000255] | 1.00807620 [1.000444, 1.016064] | 1.02819021 [0.906119, 1.155241] | 5/6/3 | 0.99512403 |

### position-tcp-memory-lindex-ab

| Case | T [min,max] | CPU [min,max] | P99 [min,max] | 负向对数T/CPU/P99 | RSS |
|---|---:|---:|---:|---|---:|
| lindex_front-k8 | 0.98292195 [0.977938, 0.985664] | 1.01648926 [1.012942, 1.024549] | 1.01115429 [1.004613, 1.013902] | 6/6/6 | 1.00322501 |
| lindex_front-k128 | 0.94728456 [0.894946, 0.993216] | 1.04446362 [1.020913, 1.158643] | 1.03766106 [0.990950, 1.222743] | 6/6/5 | 1.01606017 |
| lindex_back-k8 | 0.98423873 [0.978974, 1.177023] | 1.01949422 [0.813870, 1.028713] | 1.00180998 [0.811085, 1.034452] | 5/5/3 | 1.00901939 |
| lindex_back-k128 | 0.99296084 [0.867725, 1.008958] | 1.00334149 [0.933943, 1.058778] | 1.00453491 [0.974313, 1.149876] | 4/4/4 | 1.01465358 |
| lindex_middle-k8 | 0.97930731 [0.896851, 1.009460] | 1.01707471 [0.991773, 1.079517] | 1.01378725 [0.982095, 1.111509] | 5/5/4 | 1.00991757 |
| lindex_middle-k128 | 0.97313288 [0.946157, 1.229284] | 1.03016994 [0.797397, 1.061360] | 0.99869332 [0.782181, 1.080175] | 5/5/3 | 1.01850399 |

### position-tcp-write-list-ab

| Case | T [min,max] | CPU [min,max] | P99 [min,max] | 负向对数T/CPU/P99 | RSS |
|---|---:|---:|---:|---|---:|
| list_range-k128 | 0.97771070 [0.972486, 0.984133] | 1.02869608 [1.015882, 1.037104] | 1.02755900 [1.008260, 1.040589] | 6/6/6 | 1.00552164 |

### position-tcp-write-lindex-ab

| Case | T [min,max] | CPU [min,max] | P99 [min,max] | 负向对数T/CPU/P99 | RSS |
|---|---:|---:|---:|---|---:|
| lindex_front-k128 | 0.99415111 [0.987123, 1.005410] | 1.01082584 [1.000434, 1.015452] | 0.99791385 [0.959871, 1.007589] | 5/6/2 | 1.00806627 |
| lindex_back-k128 | 0.99438217 [0.976640, 1.273503] | 1.01028195 [0.725283, 1.028930] | 1.01077614 [0.935505, 1.063079] | 5/5/4 | 0.99490861 |

### position-tcp-sync-list-ab

| Case | T [min,max] | CPU [min,max] | P99 [min,max] | 负向对数T/CPU/P99 | RSS |
|---|---:|---:|---:|---|---:|
| list_range-k128 | 0.98627966 [0.980251, 0.989415] | 1.01685867 [1.008251, 1.022218] | 1.01451783 [0.967760, 1.026549] | 6/6/5 | 1.00070449 |

### position-tcp-sync-lindex-ab

| Case | T [min,max] | CPU [min,max] | P99 [min,max] | 负向对数T/CPU/P99 | RSS |
|---|---:|---:|---:|---|---:|
| lindex_front-k128 | 0.99449216 [0.981165, 1.003424] | 1.00994219 [0.995591, 1.018058] | 0.99418838 [0.967689, 1.015050] | 4/5/2 | 1.00186677 |
| lindex_back-k128 | 0.99382321 [0.982733, 0.998020] | 1.01172291 [1.004262, 1.097916] | 1.01199759 [0.987695, 1.014718] | 6/6/4 | 1.00671217 |

## 7. 验证与未证明的内容

原六份v4分析文件、冻结v4源码和全部raw保持原字节，本报告仅新增findings.md与detail.json。128个可用receipt正文匹配；284个artifact内与2个artifact外正文不可用。缺失的产品ELF、依赖与部分源码正文没有被称为重新验hash，源/feature/profile/receipt门仍按冻结协议保留。

正式v4与独立checker均首次完整0错误。独立复核期间另有一个仅用于console展示的格式器猜错TCP RSS key，产生KeyError；该显示失败单独保留于position-independent-display-first-failure-v1.json，没有修改测量、分析器、阈值或重新运行实验，也不计作产品失败。

主证据相对evidence/：remote-position-48787437394/、analysis-position-v4/、position-acquisition.json、position-independent-recalc-v1.json及独立review/完整性材料。本报告detail.json保存全部42case、126AA检查、19单pair波动、6allocation、120Native内存对及132TCP内存对、时长/cap/sample/正确性原值与文件hash。

**最终判断保持hold030bf898。** 小幅Native收益、产品正确性门禁和AA中位合格都不能替代22格TCP同向负面及普通控制的约束；其根因尚未验证。本研究不与skip/read/owned链组合，不修改已保留的反例，不宣布最终main→PR验收或全局帕累托完成。

## 8. 原样保留19项AA单pair越界

仅描述原有波动；冻结门按四对中位，不把以下19项当新增AA门失败。

| Panel | Case | Block | Metric | Parent | Candidate | Ratio |
|---|---|---:|---|---:|---:|---:|
| position-native-list-aa | range-k128-large32768 | 0 | commands_per_second | 453586.399 | 421935.411 | 0.930220596 |
| position-native-list-aa | range-k128-large32768 | 0 | batch_p99_upper_ns | 2175 | 3871 | 1.77977011 |
| position-native-list-aa | range-k128-large32768 | 0 | cpu_ns_per_command | 2204.59722 | 2369.94993 | 1.07500359 |
| position-native-list-aa | lindex-front-k8-large32768 | 0 | commands_per_second | 4673354.28 | 4294990.19 | 0.919038005 |
| position-native-list-aa | lindex-front-k8-large32768 | 0 | cpu_ns_per_command | 213.972483 | 232.804381 | 1.08801084 |
| position-native-list-aa | lindex-back-k128-large32768 | 3 | batch_p99_upper_ns | 190 | 161 | 0.847368421 |
| position-native-list-aa | lindex-middle-k8-large32768 | 3 | batch_p99_upper_ns | 261 | 391 | 1.49808429 |
| position-native-list-aa | range-skip-right-k8-large32768 | 0 | batch_p99_upper_ns | 1399 | 915 | 0.654038599 |
| position-native-list-aa | range-skip-right-k8-large32768 | 3 | batch_p99_upper_ns | 1087 | 915 | 0.841766329 |
| position-native-list-aa | range-skip-right-k128-large32768 | 3 | batch_p99_upper_ns | 1247 | 963 | 0.772253408 |
| position-tcp-memory-list-aa | list_skip_left-k8-large32768 | 0 | commands_per_second | 264526.741 | 281534.985 | 1.06429688 |
| position-tcp-memory-list-aa | list_skip_left-k128-large524288 | 0 | commands_per_second | 50930.0647 | 55335.1263 | 1.08649236 |
| position-tcp-memory-list-aa | list_skip_left-k128-large524288 | 0 | server_cpu_ns_per_command | 19208.9541 | 17512.8626 | 0.911703078 |
| position-tcp-memory-list-aa | list_skip_right-k8-large32768 | 3 | commands_per_second | 264134.134 | 222999.315 | 0.844265416 |
| position-tcp-memory-list-aa | list_skip_right-k8-large32768 | 3 | batch_p99_upper_us | 87.743 | 105.983 | 1.20787983 |
| position-tcp-memory-list-aa | list_skip_right-k8-large32768 | 3 | server_cpu_ns_per_command | 3561.89798 | 4085.73409 | 1.14706657 |
| position-tcp-memory-list-aa | list_skip_right-k8-large524288 | 3 | commands_per_second | 57275.5964 | 54024.9927 | 0.943246271 |
| position-tcp-memory-list-aa | list_skip_right-k8-large524288 | 1 | batch_p99_upper_us | 378.111 | 312.831 | 0.827352285 |
| position-tcp-memory-list-aa | list_skip_right-k8-large524288 | 3 | server_cpu_ns_per_command | 17196.9136 | 18300.9524 | 1.06419982 |


---

# 会话 B：position 直接研究独立复核

实际审查时钟观测：2026-12-11 13:29:51 UTC / 21:29:51 Asia/Shanghai（clock 工具）。

**独立建议：暂缓整体集成 `030bf898`。** Native 普通 range、front/back/middle 及 queue 有改善，但 GET、SET、mixed50 的负面不能忽略；所有 22 个 TCP case 的吞吐中位比都低于 1、服务端 CPU 中位比都高于 1，且最关键的普通 range-k128 三模式及 Memory front-k128 六对均不利。126 个 AA 中位筛查全部合格，没有用 AA 漂移替这些回退免责。19 项单 pair-metric 越界和其他 AB 尾部波动继续完整保留。

## 1. 身份、独立方法和完整性

| 项目 | 核查结果 |
|---|---|
| Run / job / artifact | 48787437394 / 149991348449 / 16524812759 |
| 研究 commit / tree | `e6f3e7f0ed9d52bd3ac093f03494e34718d4bd0f` / `96a71dcd55e97ac668edd8dbee8fcb6299ae2a2f` |
| Baseline commit / tree | `9282c53e288455277cdcaee80ec9246690f9c3bf` / `314b4dba5aea00605f5f5cb8b1f57aa0572b0999` |
| Candidate commit / tree | `030bf898872f7a13059aa744416d4c419a1af903` / `9eaae57fa776248a78718111c731334860275876` |
| Candidate sole parent | 精确 baseline `9282c53e288455277cdcaee80ec9246690f9c3bf` |
| ZIP | 7,533,085 B，SHA256 `70f2717fc0d6d91de466c650a48b862114591e74332a3558ec69ea0ef6cf1080` |
| 全部 raw | 1,620 文件、42,665,929 B；逐字匹配冻结 v4 首次 input-inventory |
| 冻结 v4 | `90bce62e5358149b7e44dc83f876362e7a8b33f8b3cac14639a9332e318c4c92`；852/852 cells、17/17 summary 完全一致、0 integrity errors |
| 独立算术 | 首次 15,513 checks / 0 errors；另 4,886 项 barrier/memory checks / 0 errors |

这是 **9282 → Head::position-only** 的直接对照。未包含 skip/read/TTL/inline/skip_many 产品链，不能把其他分支收益转移到此候选，也不能相乘阶段中位比。生产变化是原加法后零/一圈快速余数及其 source manifest 项；源码等价与不变量审查沿用已冻结 ring-position-source-v1，最新 main/PR 的 hunk 集成审查另见 ring-position-integration-review-v1。技术 hunk 可应用不构成性能采用依据。

独立 checker 从已修正 TCP `passed` 契约的 batch checker v2 继承，只改 7 个 AST 字符串常量：身份、命名和 stage。所有非身份 AST、阈值、统计、计数与运算规则相同，差分和证明已保存。没有运行冻结 v4 的函数或任何 driver，也没有重测。v4 自身另经 AST 审查：相对 v3 只增加精确 position 白名单项和模块说明，原五研究项、全部函数/类正文及其他 AST 相同，没有基于结果放宽。

独立身份附件 position-independent-identities-v1.json 核对生产/harness、原记录 ELF labels、AA 同 ELF 与 TCP 请求/响应 shape，0 mismatch：8 个 harness 文件逐字等于已发布 e6f3e7f Git 对象与 packet；412 个 Native cell（400 performance+12 allocation）、440 个 TCP cell 的 source/head/tree/manifest/ELF 标签吻合，168 个 AA 配对（80 Native+88 TCP）同 ELF，220 个 TCP 配对的请求/响应 hash 与字节 shape 相同，3 correctness 身份吻合。缺席 ELF 正文不能重新验 hash。原始 source before/after、完整 feature、构建 profile 与计划身份均保留，不以源码标签替代实际记录。

## 2. 矩阵、顺序、时长和成本口径

42 个性能 case：Native list16 + control4，TCP Memory list10 + lindex6，Write/Sync 各 range1 + lindex2。每 case AA4/AB6、两 arm，共 840 performance cells；另 6 allocation case 各一对，共 12 cells。每个 AA case 实际 2AB/2BA，每个 AB case 3AB/3BA，逐条顺序等于固定 seed158 调度。没有丢失、重复、重排或根据结果删 cell。

全部 performance 达到 800 ms，allocation 达到 200 ms；无 cap 命中、目标时长不足或少于 100 样本。Native performance 每格 52,191–5,318,470 个 API 周期，TCP 为 2,547–19,831 个 P16 批；allocation 为 13,186–958,424 周期。所有 CPU 分母为正，全部 allocation 的零 realloc 分母保留 null，未伪造 ratio=1。

比值全部是每对 candidate/parent 后取中位；T 越高越好，CPU/P99/RSS 越低越好，不是两 arm 中位相除。构建为 Rust/Cargo 1.100.0、O3、LTO off、debug0、CGU128、jobs2，完整 core/server feature 与冻结计划一致。

Native CPU 是 Linux process CPU，包含 driver/校验等测量循环成本；RSS 从 `/proc/self/status` 在计时前后读取，代表整个进程。Native P99 是 batch1 完整 API 周期（含响应检查及析构）直方图上界。普通 LRANGE/索引各一命令；queue8 为一 LPUSH+一 RPOP 两命令，mixed50 为一 SET+一 GET 两命令，P99 仍是整个周期，未除以命令数。

TCP 440 cells 均由同一 Rust wire 测量 P16 整批交换及字节核验；真实 bins 的总数、顺序、nearest-rank P50/P99 与 wire finished 逐项一致。Native 未导出全 histogram bins，本复核只核样本数、分位顺序、最大 bucket 上界及原值比，不能声称从完整 Native bins 重新生成 P99。

TCP CPU 为 live ready/finished barrier 内的整个 server process CPU 差，包含边界成本；客户端 Rust loop CPU 单独记录，并非服务端 CPU 指标的一部分，Python adapter CPU 也单独保留。全部 440 cell 的 CPU 正值、归一化、scope、前后快照、Rust elapsed 和 barrier 身份吻合；barrier 比 Rust loop 多 0.950390–1.725143 ms，中位 1.128302 ms，未扣除。TCP P99 是闭环整批口径，不能解释为单命令/开放负载/饱和服务 P99。

## 3. 阻止整体采用的具体反例

| 目标/控制 | T | CPU | P99 | 方向和边界 |
|---|---:|---:|---:|---|
| Native GET | 0.99650486 | 1.00351905 | 1.04955446 | T/CPU 各 5/6 不利，P99 6/6 不利；AA 合格 |
| Native SET | 0.99333668 | 1.00669890 | 1.12461180 | T/CPU 各 6/6 不利，P99 5/6 不利；AA 合格 |
| Native mixed50 | 0.98427270 | 1.01597927 | 1.04524887 | T/CPU 各 6/6 不利，P99 5 升 1 同；AA 合格 |
| TCP Memory front-k128 | 0.94728456 | 1.04446362 | 1.03766106 | T/CPU 各 6/6 不利，P99 5/6 不利；AA 合格 |
| TCP Memory range-k128 | 0.98054285 | 1.02268912 | 1.00370108 | T/CPU 各 6/6 不利，P99 5/6 不利；AA 合格 |
| TCP Write range-k128 | 0.97771070 | 1.02869608 | 1.02755900 | 三指标各 6/6 不利；AA 合格 |
| TCP Sync range-k128 | 0.98627966 | 1.01685867 | 1.01451783 | T/CPU 各 6/6 不利，P99 5/6 不利；AA 合格 |

Native 普通 8 个 range/端点/middle case 的 T 中位改善约 1.37%–3.80%，其中 range128、middle128 各仍有一对 T/CPU 不利；queue T=1.02174285、CPU=0.97872358，五对有利一对不利。queue P99 中位 0.97913562，但单对最大 1.96818811，不能用中位掩盖该次尾部波动。

Native 大值跳过总体接近中性且有细小负面：left-k8/512KiB、right 四格 T 中位均低于 1；具体全表如下。TCP 22 个 case 的 T 中位全部低于 1，范围 0.94728456–0.99715303；CPU 中位全部高于 1，范围 1.00334149–1.04446362。并非所有 P99 或每个 pair 都恶化，完整方向保留。

源码只改 list 地址换算并不允许删除字符串控制回退。其根因尚未由机器码、计数器或其他独立实验定位，不擅自判作代码布局、调度噪声或算法本身。正确语义、局部除法减少与嵌入式目标收益均不足以支持全链路帕累托改善。

## 4. 全部 42 个 AB case

T/CPU/P99/RSS 为六对中位。方向列顺序均为候选数值“升/降/同”；T 升较好，CPU/P99 升较差。所有 case 对应 AA 中位资格都合格。完整精度、min/max、valid_ratios 和每对原值在 position-independent-recalc-v1.json 中。

### position-native-list-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | CPU升/降/同 | P99升/降/同 |
|---|---:|---:|---:|---:|---|---|---|
| range-k8-large32768 | 1.01369414 | 0.98646936 | 0.93877165 | 0.97850276 | 6/0/0 | 0/6/0 | 0/6/0 |
| range-k128-large32768 | 1.02178485 | 0.97872100 | 0.98197833 | 0.97502149 | 5/1/0 | 1/5/0 | 1/5/0 |
| lindex-front-k8-large32768 | 1.01546111 | 0.98478031 | 0.85259408 | 0.99050372 | 6/0/0 | 0/6/0 | 0/6/0 |
| lindex-front-k128-large32768 | 1.02171321 | 0.97875996 | 0.82456140 | 0.99048759 | 6/0/0 | 0/6/0 | 0/6/0 |
| lindex-back-k8-large32768 | 1.01635485 | 0.98390459 | 0.91306175 | 0.98965095 | 6/0/0 | 0/6/0 | 0/6/0 |
| lindex-back-k128-large32768 | 1.02226608 | 0.97858569 | 0.91306175 | 0.98732391 | 6/0/0 | 0/6/0 | 0/6/0 |
| lindex-middle-k8-large32768 | 1.03243723 | 0.96856788 | 0.95816733 | 0.97512986 | 6/0/0 | 0/6/0 | 0/5/1 |
| lindex-middle-k128-large32768 | 1.03798286 | 0.96341259 | 0.96294581 | 0.98287241 | 5/1/0 | 1/5/0 | 1/5/0 |
| range-skip-left-k8-large32768 | 1.00078926 | 0.99925631 | 1.00000000 | 0.96277952 | 3/3/0 | 3/3/0 | 2/1/3 |
| range-skip-left-k8-large524288 | 0.99899205 | 1.00105010 | 1.00000000 | 0.96975015 | 2/4/0 | 4/2/0 | 1/2/3 |
| range-skip-left-k128-large32768 | 1.00600168 | 0.99406665 | 0.98303287 | 0.97994427 | 5/1/0 | 1/5/0 | 1/5/0 |
| range-skip-left-k128-large524288 | 1.00842653 | 0.99164585 | 1.00000000 | 0.98153653 | 4/2/0 | 2/4/0 | 2/2/2 |
| range-skip-right-k8-large32768 | 0.99612739 | 1.00387058 | 1.01530055 | 0.96476638 | 1/5/0 | 5/1/0 | 4/0/2 |
| range-skip-right-k8-large524288 | 0.99842929 | 1.00155402 | 1.00000000 | 0.97360824 | 2/4/0 | 4/2/0 | 2/2/2 |
| range-skip-right-k128-large32768 | 0.99696181 | 1.00306049 | 1.00418848 | 0.95302183 | 2/4/0 | 4/2/0 | 3/0/3 |
| range-skip-right-k128-large524288 | 0.99907962 | 1.00090587 | 1.00271751 | 0.97362755 | 2/4/0 | 4/2/0 | 3/2/1 |

### position-native-control-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | CPU升/降/同 | P99升/降/同 |
|---|---:|---:|---:|---:|---|---|---|
| queue8-k8-large32768 | 1.02174285 | 0.97872358 | 0.97913562 | 0.96677624 | 5/1/0 | 1/5/0 | 1/5/0 |
| get-k64-large32768 | 0.99650486 | 1.00351905 | 1.04955446 | 1.00043668 | 1/5/0 | 5/1/0 | 6/0/0 |
| set-k64-large32768 | 0.99333668 | 1.00669890 | 1.12461180 | 1.01071429 | 0/6/0 | 6/0/0 | 5/1/0 |
| mixed50-k64-large32768 | 0.98427270 | 1.01597927 | 1.04524887 | 1.00481702 | 0/6/0 | 6/0/0 | 5/0/1 |

### position-tcp-memory-list-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | CPU升/降/同 | P99升/降/同 |
|---|---:|---:|---:|---:|---|---|---|
| list_range-k8 | 0.98577046 | 1.01653228 | 1.01346044 | 1.00319399 | 1/5/0 | 6/0/0 | 4/2/0 |
| list_range-k128 | 0.98054285 | 1.02268912 | 1.00370108 | 1.01013556 | 0/6/0 | 6/0/0 | 5/1/0 |
| list_skip_left-k8-large32768 | 0.97337315 | 1.02827051 | 1.01949048 | 1.00495303 | 0/6/0 | 6/0/0 | 5/1/0 |
| list_skip_left-k8-large524288 | 0.99209935 | 1.00674538 | 0.98033850 | 0.99549192 | 2/4/0 | 6/0/0 | 3/3/0 |
| list_skip_left-k128-large32768 | 0.97870558 | 1.02467726 | 1.01791648 | 0.99828528 | 0/6/0 | 6/0/0 | 5/0/1 |
| list_skip_left-k128-large524288 | 0.99715303 | 1.00464731 | 1.00168387 | 1.00182856 | 0/6/0 | 6/0/0 | 3/3/0 |
| list_skip_right-k8-large32768 | 0.98437660 | 1.01952862 | 1.01446034 | 1.00771674 | 0/6/0 | 6/0/0 | 4/1/1 |
| list_skip_right-k8-large524288 | 0.99306583 | 1.00704083 | 1.02283221 | 1.00944054 | 0/6/0 | 4/2/0 | 3/3/0 |
| list_skip_right-k128-large32768 | 0.98397692 | 1.01794427 | 1.01407646 | 1.00372004 | 2/4/0 | 6/0/0 | 4/2/0 |
| list_skip_right-k128-large524288 | 0.99150021 | 1.00807620 | 1.02819021 | 0.99512403 | 1/5/0 | 6/0/0 | 3/3/0 |

### position-tcp-memory-lindex-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | CPU升/降/同 | P99升/降/同 |
|---|---:|---:|---:|---:|---|---|---|
| lindex_front-k8 | 0.98292195 | 1.01648926 | 1.01115429 | 1.00322501 | 0/6/0 | 6/0/0 | 6/0/0 |
| lindex_front-k128 | 0.94728456 | 1.04446362 | 1.03766106 | 1.01606017 | 0/6/0 | 6/0/0 | 5/1/0 |
| lindex_back-k8 | 0.98423873 | 1.01949422 | 1.00180998 | 1.00901939 | 1/5/0 | 5/1/0 | 3/2/1 |
| lindex_back-k128 | 0.99296084 | 1.00334149 | 1.00453491 | 1.01465358 | 2/4/0 | 4/2/0 | 4/2/0 |
| lindex_middle-k8 | 0.97930731 | 1.01707471 | 1.01378725 | 1.00991757 | 1/5/0 | 5/1/0 | 4/2/0 |
| lindex_middle-k128 | 0.97313288 | 1.03016994 | 0.99869332 | 1.01850399 | 1/5/0 | 5/1/0 | 3/3/0 |

### position-tcp-write-list-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | CPU升/降/同 | P99升/降/同 |
|---|---:|---:|---:|---:|---|---|---|
| list_range-k128 | 0.97771070 | 1.02869608 | 1.02755900 | 1.00552164 | 0/6/0 | 6/0/0 | 6/0/0 |

### position-tcp-write-lindex-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | CPU升/降/同 | P99升/降/同 |
|---|---:|---:|---:|---:|---|---|---|
| lindex_front-k128 | 0.99415111 | 1.01082584 | 0.99791385 | 1.00806627 | 1/5/0 | 6/0/0 | 2/4/0 |
| lindex_back-k128 | 0.99438217 | 1.01028195 | 1.01077614 | 0.99490861 | 1/5/0 | 5/1/0 | 4/2/0 |

### position-tcp-sync-list-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | CPU升/降/同 | P99升/降/同 |
|---|---:|---:|---:|---:|---|---|---|
| list_range-k128 | 0.98627966 | 1.01685867 | 1.01451783 | 1.00070449 | 0/6/0 | 6/0/0 | 5/1/0 |

### position-tcp-sync-lindex-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | CPU升/降/同 | P99升/降/同 |
|---|---:|---:|---:|---:|---|---|---|
| lindex_front-k128 | 0.99449216 | 1.00994219 | 0.99418838 | 1.00186677 | 2/4/0 | 5/1/0 | 2/4/0 |
| lindex_back-k128 | 0.99382321 | 1.01172291 | 1.01199759 | 1.00671217 | 0/6/0 | 6/0/0 | 4/1/1 |

## 5. AA 全部合格但单对波动保留

126/126 AA 指标中位在原界限内：T/CPU [0.95,1.05]，P99 [0.85,1.15]；每项四个有效 ratio，尾样本未受限。AA 是预设漂移筛查，不是置信区间、显著性检验或对每个配对稳定性的保证，没有扣 AA。

以下 19 个单 pair-metric 超过同数值区间，仍计入原中位；它们不是新增 19 个 AA 资格失败。Native range128 的 block0 同时 T=0.93022060、CPU=1.07500359、P99=1.77977011；TCP right-k8/32KiB block3 T=0.84426542、CPU=1.14706657、P99=1.20787983，均完整保留。

| AA panel | Case | Block | Metric | Parent | Candidate | Ratio |
|---|---|---:|---|---:|---:|---:|
| position-native-list-aa | range-k128-large32768 | 0 | commands_per_second | 453586.399485998 | 421935.410875952 | 0.93022060 |
| position-native-list-aa | range-k128-large32768 | 0 | batch_p99_upper_ns | 2175 | 3871 | 1.77977011 |
| position-native-list-aa | range-k128-large32768 | 0 | cpu_ns_per_command | 2204.59721939 | 2369.94992727 | 1.07500359 |
| position-native-list-aa | lindex-front-k8-large32768 | 0 | commands_per_second | 4673354.275630088 | 4294990.192358665 | 0.91903801 |
| position-native-list-aa | lindex-front-k8-large32768 | 0 | cpu_ns_per_command | 213.972482563 | 232.80438115 | 1.08801084 |
| position-native-list-aa | lindex-back-k128-large32768 | 3 | batch_p99_upper_ns | 190 | 161 | 0.84736842 |
| position-native-list-aa | lindex-middle-k8-large32768 | 3 | batch_p99_upper_ns | 261 | 391 | 1.49808429 |
| position-native-list-aa | range-skip-right-k8-large32768 | 0 | batch_p99_upper_ns | 1399 | 915 | 0.65403860 |
| position-native-list-aa | range-skip-right-k8-large32768 | 3 | batch_p99_upper_ns | 1087 | 915 | 0.84176633 |
| position-native-list-aa | range-skip-right-k128-large32768 | 3 | batch_p99_upper_ns | 1247 | 963 | 0.77225341 |
| position-tcp-memory-list-aa | list_skip_left-k8-large32768 | 0 | commands_per_second | 264526.74125841126 | 281534.9848061644 | 1.06429688 |
| position-tcp-memory-list-aa | list_skip_left-k128-large524288 | 0 | commands_per_second | 50930.06469030538 | 55335.12628958314 | 1.08649236 |
| position-tcp-memory-list-aa | list_skip_left-k128-large524288 | 0 | server_cpu_ns_per_command | 19208.95406360424 | 17512.862554210336 | 0.91170308 |
| position-tcp-memory-list-aa | list_skip_right-k8-large32768 | 3 | commands_per_second | 264134.13424121385 | 222999.31483460517 | 0.84426542 |
| position-tcp-memory-list-aa | list_skip_right-k8-large32768 | 3 | batch_p99_upper_us | 87.743 | 105.983 | 1.20787983 |
| position-tcp-memory-list-aa | list_skip_right-k8-large32768 | 3 | server_cpu_ns_per_command | 3561.8979802377526 | 4085.734091928251 | 1.14706657 |
| position-tcp-memory-list-aa | list_skip_right-k8-large524288 | 3 | commands_per_second | 57275.59643736241 | 54024.992734924366 | 0.94324627 |
| position-tcp-memory-list-aa | list_skip_right-k8-large524288 | 1 | batch_p99_upper_us | 378.111 | 312.831 | 0.82735229 |
| position-tcp-memory-list-aa | list_skip_right-k8-large524288 | 3 | server_cpu_ns_per_command | 17196.913626047484 | 18300.952373242042 | 1.06419982 |

## 6. Native RSS 与 TCP RSS/PSS

Native 使用 120 个 AB 配对、240 cells；before 86/120 较低、33 较高、1 相同，after 87 较低、32 较高、1 相同。配对差中位为 before −92 KiB、after −104 KiB；arm 中位分别为 4954→4926、4956→4928 KiB，两个 arm 中位的差均为 −28 KiB，不能混称配对差中位。

GET/SET/mixed50 的 after 配对差中位分别 +2/+48/+22 KiB，after ratio 分别 1.00043668/1.01071429/1.00481702。其余 17 case 的 after ratio 中位低于 1，但不是每对都下降。下表增长先逐 cell 求 after−before 再取中位；“差”是每对 candidate−parent 后取中位。

| Native case | before P/C KiB | after P/C KiB | growth P/C KiB | before配对差 KiB | after配对差 KiB | after候选较高/6 |
|---|---:|---:|---:|---:|---:|---:|
| range-k8-large32768 | 4922/4796 | 4932/4800 | 4/4 | -102 | -106 | 1 |
| range-k128-large32768 | 4880/4794 | 4904/4794 | 24/0 | -98 | -122 | 1 |
| lindex-front-k8-large32768 | 4844/4820 | 4848/4824 | 4/4 | -46 | -46 | 2 |
| lindex-front-k128-large32768 | 4890/4796 | 4890/4796 | 0/0 | -46 | -46 | 3 |
| lindex-back-k8-large32768 | 4836/4786 | 4840/4790 | 4/4 | -50 | -50 | 2 |
| lindex-back-k128-large32768 | 4838/4794 | 4862/4794 | 0/0 | -38 | -62 | 2 |
| lindex-middle-k8-large32768 | 4876/4766 | 4902/4770 | 4/4 | -98 | -122 | 2 |
| lindex-middle-k128-large32768 | 4908/4820 | 4908/4820 | 0/0 | -60 | -84 | 1 |
| range-skip-left-k8-large32768 | 5226/5038 | 5250/5038 | 0/0 | -194 | -194 | 1 |
| range-skip-left-k8-large524288 | 8102/7836 | 8102/7836 | 0/0 | -244 | -244 | 1 |
| range-skip-left-k128-large32768 | 5292/5118 | 5316/5118 | 0/0 | -106 | -106 | 1 |
| range-skip-left-k128-large524288 | 8106/7912 | 8106/7912 | 0/0 | -150 | -150 | 1 |
| range-skip-right-k8-large32768 | 5244/5056 | 5290/5056 | 0/0 | -174 | -188 | 1 |
| range-skip-right-k8-large524288 | 8138/7892 | 8138/7892 | 0/0 | -214 | -214 | 1 |
| range-skip-right-k128-large32768 | 5312/5064 | 5336/5064 | 0/0 | -226 | -250 | 0 |
| range-skip-right-k128-large524288 | 8040/7864 | 8040/7864 | 0/0 | -190 | -214 | 1 |
| queue8-k8-large32768 | 5056/4832 | 5060/4836 | 4/4 | -170 | -170 | 0 |
| get-k64-large32768 | 4580/4608 | 4580/4608 | 0/0 | 0 | 2 | 3 |
| set-k64-large32768 | 4512/4528 | 4514/4528 | 2/0 | 60 | 48 | 4 |
| mixed50-k64-large32768 | 4542/4538 | 4542/4538 | 4/0 | 22 | 22 | 4 |

TCP 22 个 AB case 的 after RSS/PSS 中位比均为 18 升、4 降；RSS 范围 0.99490861–1.01850399，PSS 范围 0.99378276–1.02064336。下表给全部 case；完整六对 before/after/growth 的绝对值在 position-independent-barrier-memory-v1.json。RSS/PSS 是整个进程，不能据此声称对象布局节省或精确归因于机器码体积。

| TCP panel / case | RSS before ratio | RSS after ratio | RSS after配对差 KiB | PSS before ratio | PSS after ratio | PSS after配对差 KiB |
|---|---:|---:|---:|---:|---:|---:|
| position-tcp-memory-list-ab / list_range-k8 | 1.00755219 | 1.00319399 | 50 | 1.00962269 | 1.00352563 | 48.5 |
| position-tcp-memory-list-ab / list_range-k128 | 1.01090164 | 1.01013556 | 158 | 1.01287037 | 1.01211290 | 166 |
| position-tcp-memory-list-ab / list_skip_left-k8-large32768 | 1.00499260 | 1.00495303 | 80 | 1.00647972 | 1.00642151 | 91.5 |
| position-tcp-memory-list-ab / list_skip_left-k8-large524288 | 0.99545998 | 0.99549192 | -82 | 0.99559970 | 0.99563385 | -72 |
| position-tcp-memory-list-ab / list_skip_left-k128-large32768 | 0.99790181 | 0.99828528 | -28 | 0.99907763 | 0.99950144 | -7.5 |
| position-tcp-memory-list-ab / list_skip_left-k128-large524288 | 1.00151768 | 1.00182856 | 34 | 1.00245080 | 1.00279026 | 46 |
| position-tcp-memory-list-ab / list_skip_right-k8-large32768 | 1.00777871 | 1.00771674 | 124 | 1.00805267 | 1.00797891 | 111.5 |
| position-tcp-memory-list-ab / list_skip_right-k8-large524288 | 1.00950734 | 1.00944054 | 172 | 1.01302617 | 1.01292428 | 211.5 |
| position-tcp-memory-list-ab / list_skip_right-k128-large32768 | 1.00374980 | 1.00372004 | 60 | 1.00478294 | 1.00473963 | 67 |
| position-tcp-memory-list-ab / list_skip_right-k128-large524288 | 0.99508998 | 0.99512403 | -90 | 0.99373435 | 0.99378276 | -103 |
| position-tcp-memory-lindex-ab / lindex_front-k8 | 1.00275768 | 1.00322501 | 50 | 1.00400199 | 1.00435988 | 59.5 |
| position-tcp-memory-lindex-ab / lindex_front-k128 | 1.01143514 | 1.01606017 | 250 | 1.01417026 | 1.02064336 | 280 |
| position-tcp-memory-lindex-ab / lindex_back-k8 | 1.00697471 | 1.00901939 | 138 | 1.01023581 | 1.01253055 | 168 |
| position-tcp-memory-lindex-ab / lindex_back-k128 | 1.01469119 | 1.01465358 | 228 | 1.01694930 | 1.01670958 | 226 |
| position-tcp-memory-lindex-ab / lindex_middle-k8 | 1.01245055 | 1.00991757 | 152 | 1.01499622 | 1.01002849 | 135 |
| position-tcp-memory-lindex-ab / lindex_middle-k128 | 1.02083607 | 1.01850399 | 282 | 1.02260325 | 1.01992431 | 265.5 |
| position-tcp-write-list-ab / list_range-k128 | 1.00556438 | 1.00552164 | 92 | 1.00696261 | 1.00690230 | 102 |
| position-tcp-write-lindex-ab / lindex_front-k128 | 1.00920094 | 1.00806627 | 136 | 1.00859321 | 1.00732187 | 109.5 |
| position-tcp-write-lindex-ab / lindex_back-k128 | 0.99486973 | 0.99490861 | -86 | 0.99520016 | 0.99524134 | -71 |
| position-tcp-sync-list-ab / list_range-k128 | 1.00070982 | 1.00070449 | 12 | 1.00003343 | 1.00003315 | 0.5 |
| position-tcp-sync-lindex-ab / lindex_front-k128 | 1.00164514 | 1.00186677 | 32 | 1.00139596 | 1.00164760 | 25 |
| position-tcp-sync-lindex-ab / lindex_back-k128 | 1.00640735 | 1.00671217 | 114 | 1.00911067 | 1.00943102 | 142.5 |

## 7. 分配、正确性与持久化边界

6 个 allocation case 各一对 200 ms，计数/请求字节全部相同；所有 realloc 都是 0→0，ratio 为 null。原普通 catalog 中的 large32768 后缀是通用参数标签，普通成员仍为 32 B。

| Allocation case | alloc calls P→C | requested bytes P→C |
|---|---:|---:|
| range-k128-large32768 | 2→2 | 128→128 |
| lindex-middle-k128-large32768 | 3→3 | 152→152 |
| lindex-front-k8-large32768 | 2→2 | 128→128 |
| lindex-back-k8-large32768 | 3→3 | 152→152 |
| range-skip-left-k128-large524288 | 3→3 | 524416→524416 |
| lindex-skip-right-k128-large524288 | 4→4 | 524440→524440 |

两个 wrapped 512KiB 诊断仍请求 524416/524440 B，每周期仍是 3/4 次分配。此 Head::position-only 候选没有去掉原大值复制路径；不能沿用 skip 链的分配收益。

三份 correctness 原 JSONL 与 result 观察、字节数及 SHA 一致；Memory 573、Write 658、Sync 658 个完整观察/请求，RESP2/RESP3 与 final_state_verified 通过。Write/Sync 各一次 ACK 后 SIGKILL/reopen。另 120 个 durable performance cell 的 reopen=true，但正式计时都是读，恢复检查涉及 setup，不代表持续写吞吐、掉电证明或所有故障注入。LTRIM 是正确性覆盖。

440 TCP cell 的完整响应字节核验为 true，wire_driver_used=true；native_raw_bytes_verified、physical_wrap_verified 均为 false。它检查公共内容/DUMP/TTL/no-evict 与同迹 Native fixture，并未直接读取 TCP 服务内部 ring 编码。Native 物理 fixture 与业务返回检查按冻结 probe 原协议执行，未扩大到新语义。

## 8. 文件、错误保留与采用边界

正式 v4 与本次独立 checker 首次都成功，无测量/分析失败被删。一次事后控制台表格展示曾猜错 TCP RSS 字段名而 KeyError；实际冻结字段为 server_memory.rss_kib。该展示错误已另存 position-independent-display-first-failure-v1.json，只修正显示选择，没有改变 checker、raw、v4、阈值或任何 metric。与此前 batch checker 的 440 个状态误报是不同事件；此轮继承已正确的 ok/passed 分流，并未发生 440 个新失败。

相对 evidence/ 的独立证据入口：

- position-independent-checker-v1.py、position-independent-checker-adaptation-v1.patch/json：身份常量增量及 AST 证明。
- position-independent-recalc-v1.json：全部 17 panel、42 AB case、398 metric 记录、1918 pair 记录、全部 AA、Native 120 个 RSS 配对。
- position-independent-barrier-memory-v1.py/json：额外 4,886 检查、TCP 22 case 全部 RSS/PSS 前后/增长及 barrier 成本口径。
- position-independent-integrity-v1.json：原 1620 文件与 v4 首次 inventory 全量一致，冻结六分析文件及 v4 SHA。
- position-independent-analyzer-v4-review-v1.json：v3→v4 白名单 AST 独立证明；没有执行 v4 或重跑旧研究。
- position-independent-identities-v1.json：生产/harness/ELF label/配对 shape 身份；缺 ELF 正文限制保留。
- ring-position-source-v1/、ring-position-integration-review-v1.md/json：原整数等价证明与最新集成审查。

本报告只评价这次固定 profile、单 runner 的直接 9282→030bf 对照。不把 Native 局部收益扩展为 TCP 全链路收益，不声称主分支全部回退已消除或竞品领先，不将此前 pop 有效成果一并否定。当前完整证据支持保留 position 作为已实现且有反例的候选，**暂缓整体性能集成**。
