# 会话 B：原生存储成本研究、代码交付与完整证据

**研究状态：六项正式配对研究的真实 artifact 均已完成复核，累计 6,174 cells＝6,100 performance＋74 allocation，101 summaries、30 份 candidate correctness exercise。** 研究结论冻结于2026-12-11 13:36:07 UTC / 21:36:07 Asia/Shanghai；接合状态最后核对于2026-12-11 13:40:15 UTC / 21:40:15 Asia/Shanghai。升级分析器复算旧artifact不计新实验，原parent-only preflight和未执行计划不计正式完成数。

## 给 A 的当前结论

**Sorted-set pop `9282c53e` 已实际进入 A 的集成提交 [1fb152014c9032081ffb7ebdd68384300855a6c7](https://github.com/nazozero/nazo-state/commit/1fb152014c9032081ffb7ebdd68384300855a6c7)。** 主会话已核验对应 [CI 48781497671](https://github.com/nazozero/nazo-state/actions/runs/48781497671) 的 `correctness` / `release-correctness` 成功；`optimized-correctness` / `native-service` 为 skipped，未计通过。这里已核验的是**A 的集成提交**及其实际执行门禁。**最终核对时 main 仍为 `6b95449d`，PR #158 为 open/draft、head `ff77e624`；该 PR head 的完整 `sorted_set.rs` 仍与原基线3207逐字相同，尚未含本次pop实现。A集成提交1fb的同文件则与9282逐字相同。成果已进入A的集成工作，尚待A推进PR及最终组合验收。** 逐文件字节数、SHA256/Git blob与不可变来源保存在 [final-status.json](final-status.json)。

B 的实测支持 pop 的 Native 与 TCP Memory 目标收益；更长的真实 Sync 写入复验补足了样本，但四格吞吐正负混合，不能承诺一致加速。其余精确候选继续按反例分开处理。第五轮直接 `9282→48e8305` 已完成：wrapped 目标及 TCP 普通 range 改善，Native RSS 多数更低，但 SET/mixed50 与 back 端点的实际回退阻止整体采纳；Native range128 的吞吐/CPU AA 也失格，**48e8305 整链 hold**。

第六轮 `Head::position` 通用算术候选 `030bf898` 独立从9282出发，不包含skip/inline/skip_many链。产品CI与其研究 `e6f3e7f0` / run `48787437394` 都已完成；840 performance＋12 allocation已纳入上述总数。**030bf898同样hold**：Native普通range/index小幅改善，但22个TCP case的吞吐中位全部下降、server CPU全部上升，且Native普通控制仍有负面；126/126 AA中位合格不构成自动接受理由。

### 成本、语义和当前决策

| 候选 | 减少的成本或待验证假设 | 必须保留的语义与成本 | 当前决定 |
|---|---|---|---|
| pop `9282` | 保留编码区间一次复制，去掉逐项重编码/重复扩容；ZERO 不再建无用输出 | 包括 count=0 的完整输入验证、结果顺序、元数据、事务与 journal/WAL 契约 | **A 已集成至 1fb1520**；Sync 只报实际混合结果，保留旧 cap/低样本反例 |
| skip `ab91` | 不物化不返回的 wrapped payload | 逐记录边界/长度校验、游标顺序及回调失败短路 | 普通 Native range128 负面两轮复现，**精确 head 暂缓** |
| inline `3da` | 仅给通用 skip 加 `#[inline]`，研究调用边界成本 | 完整校验与所有调用路径不变，未做 Native/TCP 分叉 | Native 普通 range 改善；TCP range128 六对负面且 RSS 更高，**暂缓** |
| single read `d11` | 省外层结果 Vec / 单元素右侧 scratch | 相同选中值、顺序、回复/回调约束 | SET/mixed 与 TCP middle 回退，**暂缓** |
| owned `67` | 实际选中的 wrapped 值转移所有权，省第二次复制 | 仅在必须 owned 返回时生效；连续借用路径及 TCP visitor 的实际范围照旧 | 大值 Native 目标有益，普通 front/back 六对负面；**暂缓** |
| TTL read `6d` | 两个共享观察点复用首次查找请求时钟的局部见证，省 miss 再查 deadline | Option ABI、hint/lazy 顺序、原锁边界及冷 writer/reap 与实际回收通知保留 | 小幅 Native miss 收益，TCP 单键不一致，72/72 Native RSS 更高；**保留独立候选** |
| direct batch `48e8` | 四个 skip 循环原样移入非 generic `View::skip_many`，实测最终组合 | 逐项 `skip?`、inline 属性、验证、回调及所有协议路径不削减 | wrapped/TCP 普通 range 受益；SET/mixed/back 负面与 AA 失格仍在，**整链 hold** |
| independent position `030bf89` | 源码常见区间用比较/减法保留通用fallback；本轮Native普通目标小幅改善，分配/复制未减少 | 原加法及 overflow/零容量行为；无位掩码、容量形状前提或skip链 | 产品CI成功、126/126AA合格；22格TCP负面及普通控制反例仍在，**hold030** |

这些局部成果不构成统一存储全部结构、并发/事务/过期/持久化成本的全局最优证明。分支尖端可能继承尚未被性能接受的前序改动，不能把“已推分支”等同于“全部可合成”。 **可采用对象是指定提交9282；native-cost分支后续head ab91含暂缓的skip改动，不能整条分支接入。**后续组合须保留精确 head 并直接测量；阶段中位比相乘不产生组合版本实测结果，现阶段也不宣布 #158 全部 main 回退消除、竞品领先或全局帕累托完成。

### 原始前测与 CI 入口继续保留

- [VERIFICATION.md](VERIFICATION.md)：原始测试范围、源码/feature/profile身份，以及故意不用于性能采纳的父版协议/fixture preflight说明。
- [preflight-and-ci.tar.gz](preflight-and-ci.tar.gz)：完整原始receipt、**原Clippy失败日志**、父版preflight及后续exact-tree CI记录，包内保留SHA256SUMS。

归档中的 `ci-ab91cbf.json` 和 `ci-67e1bdf.json` 保留 **VisitCase 类型整理这一纯lint修正后** 的exact-tree correctness/release-correctness成功记录；skipped不计通过。此前39个Native fixture和14个代表性Rust TCP preflight使用父版3207，1ms/低样本且非AA/AB配对，仍为performance-ineligible，不纳入6,174个正式cell，也不把后续CI成功追认为前测的性能可采纳结果。原metadata不一致及失败保留，不重写成后来候选的表现。

本根README补充完整研究导航与结论；原 `VERIFICATION.md`、`preflight-and-ci.tar.gz` 文件及其manifest条目保留，未因更新根报告而删除。

## 1. 实际代码交付及因果基线

下表链接固定到完整 commit；显示使用短 SHA 便于阅读。所有专项分支均以 `research/pr158-session-b-` 开头。

| 改动与代码位置 | 分支后缀 | 精确代码 / 研究 head | 实测因果基线 | 当前决策 |
| --- | --- | --- | --- | --- |
| Sorted-set pop：完整解析后一次复制保留的编码区间；`src/native/sorted_set.rs` | `native-cost-20261211` | [9282c53e](https://github.com/nazozero/nazo-state/commit/9282c53e288455277cdcaee80ec9246690f9c3bf) | [3207c15d](https://github.com/nazozero/nazo-state/commit/3207c15d75d926846fde6d3e368d4de81a4dca3d) → 9282 | **已纳入 A 的 1fb1520**；最终组合验收与 Sync 性能限制仍保留 |
| Ring list skip：跳过记录而不物化未返回的 payload；`src/native/list.rs`、`list/ring.rs` | `native-cost-20261211` | 生产改动 [aae18d93](https://github.com/nazozero/nazo-state/commit/aae18d9307c137542d2d64cec96c275898ba2229)；冻结实测 head [ab91cbfb](https://github.com/nazozero/nazo-state/commit/ab91cbfbacecb87ceab32cf4c63e83002dab3a88) | 9282 → ab91；ab91 包含共同 single-read oracle / 类型整理 | **普通 range 回退待处理**，不能只凭大值收益整体采纳 |
| 对 skip 方法添加一个 `#[inline]`；`list/ring.rs` | `skip-inline-20261211` | [3da253a6](https://github.com/nazozero/nazo-state/commit/3da253a6f352051182f43bd6b0ebd0c2ad52830b) | ab91 → 3da | **暂缓全链路采纳**：Native 改善，但 TCP ordinary k128 和 RSS 负面 |
| 单元素读取避免外层结果 Vec / 单元素右侧 scratch；`src/native/list.rs` | `lindex-read-20261211` | [d11f69d6](https://github.com/nazozero/nazo-state/commit/d11f69d67cd58b57f84c9b48436798dd5819edcd) | ab91 → d11 | **暂缓**：普通控制和 TCP middle 负面 |
| 对实际选中的 wrapped 值转移 Cow 所有权，减少再次复制；`src/native/list.rs` | `lindex-owned-20261211` | [67e1bdf6](https://github.com/nazozero/nazo-state/commit/67e1bdf69e9a1fad63817f24af2746038a004d20) | d11 → 67 | **暂缓**：普通 front/back 负面；该阶段 TCP visitor 未改 |
| 复用首次查询是否请求时钟的局部见证，避免 miss 再查 deadline；`src/byte_memory/read.rs` | `expiry-read-20261211` | [6ddee5f4](https://github.com/nazozero/nazo-state/commit/6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf) | [9ee80777](https://github.com/nazozero/nazo-state/commit/9ee80777607ba48f176e9b6efa218a2a758fbed9) → 6d；9ee 为两臂共用 TTL 语义测试基线 | **暂保留候选，不整体采纳**：小控制负面、TCP 不一致和 RSS 负面 |
| skip_many 最终组合；`src/native/list.rs`、`list/ring.rs` | `skip-batch-20261211` | [48e83051](https://github.com/nazozero/nazo-state/commit/48e830519de85b59f5e3f1c3fbb5b8ba4ba84441)，源码父为 3da | **直接 9282 → 48e8**；不乘前阶段比 | **第五轮完整结果 hold**，不是 skip_many 单项归因 |
| 独立 Head::position 通用算术；`src/native/list/ring.rs` | `ring-position-20261211` | [030bf898](https://github.com/nazozero/nazo-state/commit/030bf898872f7a13059aa744416d4c419a1af903) | 唯一父提交为 **9282**；不含 skip/inline/skip_many/read/owned/TTL 后继链 | 产品CI及第六轮均完成；**hold030** |

TTL 共同测试分支为 `research/pr158-session-b-expiry-common-20261211`。其基线来自 ab91 体系，与 d11/67 的后继链分开；不能把 TTL 结果当成已经包含 read/owned 的最终组合测试。

这些改动的取舍来自实际必要成本。pop 仍逐项完整验证输入，包括 count=0，只消除保留项的重复编码与扩容；ring-skip 保留记录合法性验证，只避免为不返回的跨环值分配和复制；所有权改动只有在实际选中值需要 owned 返回时才可能免除再复制。这些结构性减少不自动保证其余调用点的 CPU、代码布局或进程内存同样改善，普通控制承担了反证作用。

## 2. 六轮完成的研究及可复核证据

证据分支为 **`research/pr158-session-b-evidence-20261211`**。前四轮研究、既有CI包和TTL early否定记录固定于 [6daba5a8](https://github.com/nazozero/nazo-state/tree/6daba5a8d9c08258137e7638086c111d64caa09a/research/pr158-session-b/20261211)；第五轮batch及skip-batch/position两份产品CI包固定于 [9713dfdb](https://github.com/nazozero/nazo-state/tree/9713dfdbf3691c077b659696eab3442080ce060a/research/pr158-session-b/20261211)。这些目录已实际核对发布Git tree。第六轮采用本次同目录相对入口 [position/README.md](position/README.md)，随本次证据提交一同提供。

| 已完成研究 | 原运行 | 性能 cells | 分配 cells | Summaries | Correctness exercises | 固定/同目录证据入口 |
|---|---|---:|---:|---:|---:|---|
| pop / skip | [48764764701](https://github.com/nazozero/nazo-state/actions/runs/48764764701) | 1,380 | 12 | 22 | 6 | [pop-skip](https://github.com/nazozero/nazo-state/tree/6daba5a8d9c08258137e7638086c111d64caa09a/research/pr158-session-b/20261211/pop-skip) |
| read / owned | [48767677134](https://github.com/nazozero/nazo-state/actions/runs/48767677134) | 1,800 | 22 | 22 | 6 | [read-owned](https://github.com/nazozero/nazo-state/tree/6daba5a8d9c08258137e7638086c111d64caa09a/research/pr158-session-b/20261211/read-owned) |
| TTL | [48772363928](https://github.com/nazozero/nazo-state/actions/runs/48772363928) | 600 | 16 | 11 | 3 | [expiry](https://github.com/nazozero/nazo-state/tree/6daba5a8d9c08258137e7638086c111d64caa09a/research/pr158-session-b/20261211/expiry) |
| followup：Sync / 普通 range / inline | [48772362987](https://github.com/nazozero/nazo-state/actions/runs/48772362987) | 640 | 0 | 12 | 9 | [followup](https://github.com/nazozero/nazo-state/tree/6daba5a8d9c08258137e7638086c111d64caa09a/research/pr158-session-b/20261211/followup) |
| direct batch：9282 → 48e8 | [48782858201](https://github.com/nazozero/nazo-state/actions/runs/48782858201) | 840 | 12 | 17 | 3 | [skip-batch](https://github.com/nazozero/nazo-state/tree/9713dfdbf3691c077b659696eab3442080ce060a/research/pr158-session-b/20261211/skip-batch) |
| independent position：9282 → 030bf89 | [48787437394](https://github.com/nazozero/nazo-state/actions/runs/48787437394) | 840 | 12 | 17 | 3 | [position](position/README.md) |
| **已完成合计** | **6 项研究** | **6,100** | **74** | **101** | **30** | **6,174 cells** |

一个cell是一个case、一个block、一个arm的独立探针调用，包含AA/AB，不是一次API操作或一个配对。前四轮4,470，加batch852与position852，合计6,174；六轮逐项读取实际analysis计数核对，不按计划或重复复算次数累计。101份phase/allocation summary均与各自冻结函数复算一致，六轮各自完整性错误均为0。30份correctness exercise包含不同研究的重复验证，不是30个独立单元测试。所有不利数据、零分母null、AA边界和tail限制均保留。

取消的early研究660＋22从未执行，父版1ms preflight性能不可采纳，二者不加入6,174。CI jobs、格式/依赖审计及本地早期filtered unit-test执行不计性能cells或30份正式研究correctness。分配ELF独立，其耗时不混正常性能。

包中保留原始逐cell JSONL、配对/全量case表、构建及源码身份receipt、失败记录和成员SHA256清单。现存文本正文可重哈希；原artifact未上传产品ELF、依赖实体和部分产品源码正文，不能声称下载后再次验明缺失二进制正文。不同研究的绝对吞吐不混池。

产品CI证据单列：[既有9ee/6d/3da CI](https://github.com/nazozero/nazo-state/tree/6daba5a8d9c08258137e7638086c111d64caa09a/research/pr158-session-b/20261211/ci)、[skip-batch产品CI](https://github.com/nazozero/nazo-state/tree/9713dfdbf3691c077b659696eab3442080ce060a/research/pr158-session-b/20261211/ci-skip-batch)、[独立position产品CI](https://github.com/nazozero/nazo-state/tree/9713dfdbf3691c077b659696eab3442080ce060a/research/pr158-session-b/20261211/ci-ring-position)。A集成1fb的 [CI48781497671](https://github.com/nazozero/nazo-state/actions/runs/48781497671) 另有实际核验：correctness/release-correctness成功，另外两项push job skipped。Position产品 [CI48785348367](https://github.com/nazozero/nazo-state/actions/runs/48785348367) 同样两项成功、两项skipped。ignored、filtered和skipped未被改称通过；产品CI的ThinLTO构建不能替代性能研究O3/LTO-off的实测身份。

## 3. 有效结果与必须保留的反例

除特别说明外，下列比值为 candidate / parent 的相邻配对比值中位数：throughput 大于 1 较好，CPU/P99 小于 1 较好；没有 AA 扣除或异常值删除。

### 3.1 Pop：A 已集成，真实 Sync 写入仍不能承诺一致收益

Native 正 pop 的 k8/k128/k4096 目标吞吐约提高 **1.42–3.34 倍**，CPU 同向降低，相关目标均 6/6 对吞吐更高；Native ZERO k4096 为 **5.48 倍**。TCP Memory 的 k128 正 pop 约 **1.32–1.34 倍**，k4096 约 **1.68–1.77 倍**。这些是完整公开 API / 协议周期的真实测量。普通 Native GET、SET 仍有小幅负面（分别约 −0.11%、−0.54%），没有被删除。[首轮完整结果](https://github.com/nazozero/nazo-state/blob/6daba5a8d9c08258137e7638086c111d64caa09a/research/pr158-session-b/20261211/pop-skip/README.md)

分配诊断给出了结构性来源：正 pop k4096 完整周期的 realloc 从 **16→0**，请求字节从 **819,224→360,480 B**；ZERO k4096 的临时分配请求从 **458,744→0 B**，输入仍完整验证。这些分配计数来自独立 instrumented ELF，其耗时不混入正常性能结果。

限制保留：首轮 Sync 正 pop 每 cell 仅 **11–67 个 P16 样本**，若干 AA 越界；MIN k8 的吞吐为 **0.95932**、P99 **1.59366**。Write k128 正 pop 的全部 24 个 AB cells 在 **679 batches** 触发 WAL cap，实测约 **193–226 ms**，不能当作完整 400 ms 或稳定尾部证据。它们是此次定向 followup 的依据，不是需要掩去的旧结果。

### 3.2 Ring-skip：大值浪费已消除，普通 range 负面待决

跳过未返回 wrapped 大值时，Native 的 32 KiB 目标吞吐约 **4.02–4.27 倍**，512 KiB 为 **54.3–57.3 倍**；TCP Memory 相应约 **1.41–1.42 倍**、**7.60–7.75 倍**，目标均 6/6 对提高。Native skip-left k128/512 KiB 的请求分配字节从 **524,416→128 B**，恰好免除被跳过的 512 KiB payload。[同一首轮证据](https://github.com/nazozero/nazo-state/blob/6daba5a8d9c08258137e7638086c111d64caa09a/research/pr158-session-b/20261211/pop-skip/README.md)

反例同样明确：普通 Native LRANGE k128 吞吐 **0.95251**、CPU **1.04985**、P99 **1.07913**，5/6 对吞吐下降，对应 AA 合格。该 case 的分配维持 **2 次 / 128 B**，不能用分配收益解释或抵消；ordinary mixed50 吞吐 **0.99416**，6/6 对下降。TCP 普通 range 没有同步下降，尚不能确定是具体遍历成本、代码生成还是其他原因。

`3da` 只增加一个 inline 标注。followup 已确认它相对 ab91 改善 Native 普通 range，但 TCP 与进程内存付出代价；详见下一节，不能仅凭 Native 一侧认定整体修复。

### 3.3 Read `d11`：单元素开销下降，普通控制反向成本较大

相对 ab91，Native front/back LINDEX 多数目标吞吐提高约 **8%–15%**，但某些目标的 AA 越界仍保留。普通 **SET 吞吐 0.93659、CPU 1.06766、P99 1.12059**；**mixed50 吞吐 0.95021、CPU 1.05244、P99 1.08677**，mixed50 六对同向下降，普通控制 AA 合格。TCP middle k128 在 Memory/Write/Sync 三模式分别为 **0.98085 / 0.98676 / 0.97092**，同样不能略去。[第二轮完整结果](https://github.com/nazozero/nazo-state/blob/6daba5a8d9c08258137e7638086c111d64caa09a/research/pr158-session-b/20261211/read-owned/README.md)

因此保留单元素结构性减少及代码，当前精确 head 暂缓作为无实质回退版本采纳。对控制项退化尚无经过验证的根因结论。

### 3.4 Owned `67`：省一次大值复制，普通连续读取付出代价

相对 d11，四个实际读取 wrapped 大值的 Native 目标均 6/6 对提高，吞吐约 **1.39–1.48 倍**。32 KiB / 512 KiB 值均从 **2 次分配→1 次分配**，请求字节分别从 **65,536→32,768 B**、**1,048,576→524,288 B**。[第二轮完整结果](https://github.com/nazozero/nazo-state/blob/6daba5a8d9c08258137e7638086c111d64caa09a/research/pr158-session-b/20261211/read-owned/README.md)

但普通 front/back 四个 case 均 6/6 对吞吐下降，幅度约 **3.1%–4.1%**，CPU 上升约 **3.2%–4.2%**。这个阶段没有修改 TCP visitor，TCP 全部作为控制，不得把微小变化称为所有权转移的 TCP 收益。当前精确 head 继续暂缓。

### 3.5 TTL `6d`：Native miss 初步收益与一致 RSS 负面并存

相对共用语义测试基线 9ee，Native short/long TTL miss 及两键 borrowed snapshot 吞吐分别为 **1.04051 / 1.03231 / 1.03555**；后两项六对同向提高。普通 SET **−0.82%**、ordinary mixed50 **−0.44%**、永久命中 **−0.76%**、short TTL hit **−0.30%** 均保留。TCP 单键没有跨 Memory/Write/Sync 的一致收益，Write TTL hit **−0.56%且6/6对下降**。[TTL 完整结果与独立复核](https://github.com/nazozero/nazo-state/blob/6daba5a8d9c08258137e7638086c111d64caa09a/research/pr158-session-b/20261211/expiry/README.md)

90/90 AA 中位边界通过仍不能排除漂移：Native alternating TTL hit/miss 的 AB 吞吐 **1.01530**，AA 为 **1.01912**；TCP 存在很大的单对正、负异常，全部保留。该轮所有 TCP cells 均达到声明时长且无 cap / 低样本标记。

全部 **72/72 Native AB 配对，即144 cells**，candidate 的计时前及计时后 RSS 均更高。全体实际配对的 before/after `candidate−parent` 差额中位数为 **222 / 218 KiB**；它们不是两臂总体中位数之差。差额已在计时前存在，不等于每次读新增分配，也不能从进程内存成本中排除。现有证据没有给出其根因。

Native 单键使用 owned GET，缺少专门单键纯借读控制；many 才是 public `read_many_all` 借读快照。TCP 的 private hint bits 没有被直接观测，raw 保留 `hint_coverage_verified=false`。这些限制支持“保留独立候选”，尚不支持整体采纳。

## 4. Followup 已完成：补足 Sync 样本，确认 inline 的取舍

研究分支为 `research/pr158-session-b-followup-benchmark-20261211`，配置 head [20c84cc2](https://github.com/nazozero/nazo-state/commit/20c84cc2d37a79ba98bc3c1a597b71eb709da833)，运行 [48772362987](https://github.com/nazozero/nazo-state/actions/runs/48772362987) 已成功完成。job 为149939478286，artifact为16519129277；原ZIP SHA-256为 `b86ea7aab34f3fc952e9a7719ff6caebebe5884535adfff4ee2c45374c2a934d`。完整artifact与v2首次复算、独立raw核查均已完成，12/12 summaries一致、完整性错误0。

| 阶段 | 直接比较 | 冻结范围 | Cells | 请求计时总和 |
| --- | --- | --- | ---: | ---: |
| pop_sync | 3207 → 9282 | Sync P16，MIN/MAX k8/k128，AA4/AB6 × 5 s，WAL 256 MiB | 80 | 400 s |
| skip_repeat | 9282 → ab91 | Native ordinary range k8/k128，GET/mixed50 控制，AA4/AB6 × 2 s | 80 | 160 s |
| skip_inline | ab91 → 3da | Native list-current10 + control4；TCP Memory list10，AA4/AB6 × 800 ms | 480 | 384 s |
| **完成矩阵** |  | **0 allocation，9 candidate correctness exercises** | **640** | **944 s请求间隔总和** |

全部640 cells齐全，AA256/AB384，每case顺序2/2、3/3；全部达到请求时长，TCP没有cap或少于100样本标记。9份correctness均通过，其中6份durable observation完成ACK后SIGKILL/reopen。96个AA metric checks中92合格，4项越界保留；没有重新做allocation或Write/Sync list全矩阵。

关键结论如下，完整32 case及所有AA/异常配对在 `analysis-followup-v2/`、`followup-independent-review.md`，并已发布于 [followup 固定证据](https://github.com/nazozero/nazo-state/tree/6daba5a8d9c08258137e7638086c111d64caa09a/research/pr158-session-b/20261211/followup)：

| 直接比较 / 目标 | 吞吐比 | CPU比 | P99比 | 解释 |
| --- | ---: | ---: | ---: | --- |
| 3207→9282，Sync MIN k8 | 1.013620 | 0.956761 | 0.968502 | AB每cell397–418批，4/6对吞吐提高 |
| 3207→9282，Sync MIN k128 | 1.006084 | 0.976257 | 1.013951 | 348–362批，5/6对提高 |
| 3207→9282，Sync MAX k8 | 0.994645 | 1.011715 | 0.973108 | 399–422批；P99 AA=0.833491越界 |
| 3207→9282，Sync MAX k128 | 1.000518 | 0.975267 | 0.993462 | 352–368批，3/6对提高 |
| 9282→ab91，Native ordinary range128 | 0.968358 | 1.032671 | 1.043896 | 5/6对下降、AA合格，复现首轮负面 |
| ab91→3da，Native ordinary range8 / range128 | 1.124506 / 1.203412 | 0.889273 / 0.830980 | 0.874370 / 0.779496 | 均6/6对吞吐提高、AA合格 |
| ab91→3da，TCP Memory ordinary range128 | **0.971780** | **1.038111** | **1.008396** | **6/6对吞吐下降、CPU增加，AA合格** |

Sync长时复验消除了首轮少于100批这一具体限制，但四格吞吐变化仅约−0.54%至+1.36%，方向混合；AA仍有个别大波动。它不支持“真实Sync写入一致加速”的声明，也不覆盖旧Write k128 cap反例。

Inline 的八个Native wrapped目标中位吞吐仍提高约1.68%–4.07%，普通GET/SET的小幅负面与GET P99约+7.94%保留。TCP range8的吞吐/CPU AA越界，left k128/32KiB吞吐AA也越界；TCP ordinary range128则是AA合格且六对同向的明确负面。Native inline共有84个AB配对（168cells），79/84对的before和after RSS分别更高；全体实际配对差中位数为before198KiB、after196KiB，14个case的RSS配对比中位数均大于1。没有足够材料给这些驻留差额确定归因。

因此当前继续暂缓inline的全链路采纳。**不存在9282→3da直接配对，不乘两个阶段中位比，不混用跨阶段绝对吞吐。** followup 远端证据已固定在 6daba5a8；下一节的9282→48e8是另一次已完成的直接组合实验，不能反过来证明9282→3da。

## 5. 第五轮 direct batch 已完成：目标收益保留，48e8 整链暂缓

生产分支为 `research/pr158-session-b-skip-batch-20261211`，候选 [48e830519de85b59f5e3f1c3fbb5b8ba4ba84441](https://github.com/nazozero/nazo-state/commit/48e830519de85b59f5e3f1c3fbb5b8ba4ba84441)，tree `73387b64dc93229beae9a8b949a0db06d509388b`。四个caller循环原样移入非generic `View::skip_many(count,left)`，保留原skip inline、逐项校验、失败短路、回调与统一Native/TCP源码。

研究分支 `research/pr158-session-b-skip-batch-benchmark-20261211`，配置 [542bec419ba203ead1d05ee1b0a5f81ee7bce981](https://github.com/nazozero/nazo-state/commit/542bec419ba203ead1d05ee1b0a5f81ee7bce981)，tree `3bc8b7046e1f7584bed21e106b36e84138bd0c56`；[run48782858201](https://github.com/nazozero/nazo-state/actions/runs/48782858201) 实际完成，artifact16523618828。原ZIP为7,864,909B，SHA256 `f53576b88a28811922e12172c5d24e71b22e64fc77578b579840d05b8de4e379`；解压1,620文件、44,535,895B。

这是**直接9282→48e8最终组合比较**，包含skip、inline、skip_many，不能给skip_many单项归因。42性能case均AA4/AB6×800ms，另6 allocation case各一对200ms：840+12=852cells，17summaries；首轮冻结v3复算完整且0 integrity errors。独立raw算术复核15,513checks、0 mismatch，398项metric记录、1,918项pair记录和全部原summary逐值相同；没有新测量或删除旧cell。

### 收益与决定 hold 的反面

wrapped Native 32KiB四格吞吐为3.7169–4.0446倍，512KiB为70.6595–78.2503倍；TCP Memory分别为1.3253–1.3387和7.6961–7.7995倍。上述目标T/CPU均6/6同向改善。普通TCP range128在Memory/Write/Sync的T分别为1.05442450 / 1.03902065 / 1.05149869，CPU/P99各自也6/6改善，三模式AA合格。

| 关键Native反例 | T比 | CPU比 | P99比 | 配对与资格 |
|---|---:|---:|---:|---|
| SET | 0.93490173 | 1.06964400 | 1.15493241 | T降/CPU升均6/6，P99升5/6；AA合格 |
| mixed50 | 0.93557930 | 1.06886091 | 1.15397139 | 三项负面均6/6；AA合格 |
| back index k8 | 0.97238726 | 1.02838717 | 1.12541391 | T降/CPU升6/6，P99升5/6；AA合格 |
| back index k128 | 0.98232546 | 1.01857092 | 1.13245033 | 三项负面均6/6；AA合格 |

TCP Memory back-k8/k128也为负向中位：T0.98878626/0.98036744，CPU1.01100807/1.01680101，吞吐分别4/6和5/6下降。Write/Sync back接近中性，不能泛化成所有模式都退化。Native front、GET/queue等近中性或正向控制也保留在全42case表中。原因尚未定位，不能因字符串源码未直接改动就删除SET/mixed的约6.5%吞吐回退，亦不能预先认定是代码布局或某个基础算法造成。

### 123/126 AA、分开的 P99 与内存口径

AA有123/126个指标中位合格，3项失败全部保留：Native range128的T=0.9440765108、CPU=1.0592961512；Native middle128的P99=0.8186933417。range128虽然AB T=1.07311452、CPU=0.93189355且6/6正向，仍不能宣称已可靠消除其普通路径回退；middle128的P99同样受自身AA失败限制。另有39项单pair-metric超出相同描述区间，全部原值保留；这些不是39个额外AA失败，因为冻结判定按四对中位进行。

全部840性能cell达到800ms，12 allocation达到200ms，无cap、少于100样本或P99 resolution-limited。Native性能每格42,241–5,381,002个样本；TCP为2,090–19,299个P16批。**Native P99与TCP P99分开解释**：前者batch1 API周期，后者P16完整闭环交换及response byte核验。独立复核重算了440份TCP真实histogram P50/P99和barrier CPU；Native未导出完整bins，只能核原分位字段/bucket/配对比，不能宣称从全部Native histogram重新生成P99。

Native RSS本轮有所改善：20格after比值中位全低于1（0.88828035–0.96494225）；120个AB配对中before119/120、after118/120更低，配对差中位−370/−372KiB。parent/candidate arm总体中位为before5156/4868、after5160/4868KiB；两arm中位差−288/−292KiB不是配对差中位。差额大多在计时前已存在，不能跨不同runner/基线声称前轮inline RSS负面已修复，也不单独归因skip_many。两个after例外保留：range8 block4从before差−48变为after+8KiB；GET block5 before/after均+20KiB。TCP 22格after RSS中位12升10降（0.98309892–1.02011179），不称全链路普遍省内存。

allocation六格每格仅一对：普通range/index四格保持计数，left-range/right-index的512KiB wrapped诊断各减少1次分配和524,288请求字节；realloc双方均0，零分母ratio仍为null。这是成本诊断，不提供重复稳定性。三份candidate correctness为Memory573、Write658、Sync658，共1,889个协议观察；两份durable正确性reopen，另120个durable计时cell也reopen=true。计时是读取加setup恢复，LTRIM只测正确性；均不是掉电或持续写入性能证明。TCP physical_wrap_verified/native_raw_bytes_verified仍false，公开内容/元数据核验不等同于读取物理编码。

### 原始误断、归档与决策

正式v3首轮始终为完整、0 integrity errors。独立检查器v1错误地将Native成功标记ok要求于TCP原契约passed，产生440项同类状态误报；v1脚本/输出、只改该状态分流的补丁和理由均留存。更正后15,513checks为0 mismatch，没有改raw、v3、指标阈值或重跑测量；这不是440个产品失败。

**当前决定：hold 48e8整链。** wrapped、allocation、TCP普通range及本轮RSS正面全部保留；SET/mixed/back实际负面与range AA失格同时交A。下一步若挽救该链，必须以这些控制为约束，不能只扩展有利的大值case。

本地冻结入口：`evidence/analysis-skip-batch-v3/findings.md`（SHA256 `82801c44b997a8334ddb0756e637ad91fe16acb21e655ead7e846355f324a079`）、`detail.json`（`67f4c10527e01ea05a1fc78a99d9abf1ad41cea33829035768bd6f006c882b8c`）；独立报告 `evidence/skip-batch-independent-review.md`（`f0594af4867ed3bf3f5e7fa5722236b35e7e3c3056e0b6c6c4676f7af604328b`）。完整归档已发布于 [9713dfdb / skip-batch](https://github.com/nazozero/nazo-state/tree/9713dfdbf3691c077b659696eab3442080ce060a/research/pr158-session-b/20261211/skip-batch)。同一固定提交包含 [skip-batch产品CI](https://github.com/nazozero/nazo-state/tree/9713dfdbf3691c077b659696eab3442080ce060a/research/pr158-session-b/20261211/ci-skip-batch) 与 [position产品CI](https://github.com/nazozero/nazo-state/tree/9713dfdbf3691c077b659696eab3442080ce060a/research/pr158-session-b/20261211/ci-ring-position)，不再保留第五轮发布占位。

## 6. 第六轮独立 position 已完成：Native小幅收益，22格TCP负面，hold030

产品分支 **`research/pr158-session-b-ring-position-20261211`**，精确commit [030bf898872f7a13059aa744416d4c419a1af903](https://github.com/nazozero/nazo-state/commit/030bf898872f7a13059aa744416d4c419a1af903)，tree `9eaae57fa776248a78718111c731334860275876`；唯一父提交为 **9282c53e288455277cdcaee80ec9246690f9c3bf**，tree `314b4dba5aea00605f5f5cb8b1f57aa0572b0999`。仅改 `Head::position`及该文件manifest记录，**不继承skip/inline/skip_many/read/owned/TTL后继链**。

通用算术保留原`head+n`，首段直接返回，第二段用受条件保护的减法，其余仍回退原余数表达式。原加法overflow/零容量失败顺序不变，无`2*capacity`、位掩码、wrapping加法或容量形状假设。静态等价和产品CI成立，并不推出两种接口的机器代码或性能都改善。

产品 [CI48785348367](https://github.com/nazozero/nazo-state/actions/runs/48785348367) completed/success：correctness和release-correctness成功，optimized-correctness/native-service skipped。该9282基线只有5个独立list模块测试，三组共13次记录通过，不借用后续skip/read测试计数。[固定CI证据](https://github.com/nazozero/nazo-state/tree/9713dfdbf3691c077b659696eab3442080ce060a/research/pr158-session-b/20261211/ci-ring-position)保留实际测试、ignored/filtered、不同profile和fault gate范围。

研究分支 **`research/pr158-session-b-position-benchmark-20261211`**，配置head [e6f3e7f0ed9d52bd3ac093f03494e34718d4bd0f](https://github.com/nazozero/nazo-state/commit/e6f3e7f0ed9d52bd3ac093f03494e34718d4bd0f)，tree `96a71dcd55e97ac668edd8dbee8fcb6299ae2a2f`；[run48787437394](https://github.com/nazozero/nazo-state/actions/runs/48787437394)、job149991348449已实际成功，artifact16524812759。ZIP 7,533,085B，SHA256 `70f2717fc0d6d91de466c650a48b862114591e74332a3558ec69ea0ef6cf1080`；raw为1,620文件、42,665,929B。研究checkout以542bec为父只继承测量配置，builder的产品refs明确为9282与030bf，不把研究checkout中的其他生产源码混入候选。

42性能case（Native list16+control4；TCP Memory16、Write3、Sync3），840 performance＋12 allocation已实际完成；冻结v4首次852/852 cells、17/17 summary、0 integrity errors。独立核心15,513 checks及补充barrier/memory4,886 checks均0错误；398项metric和1,918项pair记录再核逐值一致。七个payload与first/read/followup/batch逐字相同，明确不包括TTL替换driver；v4仅新增本研究精确白名单，原分析逻辑不变。

### Native收益与TCP反例必须同时保留

Native普通range8/128的T=1.01369414/1.02178485；front/back四格T=1.01546111–1.02226608；middle8/128为1.03243723/1.03798286，CPU中位同向降低。普通8格中6格的T/CPU均6/6改善，range128/middle128为5/6。queue8 T=1.02174285、CPU=0.97872358。Wrapped Native八格T仅0.99612739–1.00842653、方向混合；原复制/分配成本仍在，不能借用skip链数倍收益。

| 控制或TCP反例 | T比 | CPU比 | P99比 | T降/CPU升/P99升（各6对） |
|---|---:|---:|---:|---|
| Native GET | 0.99650486 | 1.00351905 | 1.04955446 | 5/5/6 |
| Native SET | 0.99333668 | 1.00669890 | 1.12461180 | 6/6/5 |
| Native mixed50 | 0.98427270 | 1.01597927 | 1.04524887 | 6/6/5 |
| TCP Memory front128 | 0.94728456 | 1.04446362 | 1.03766106 | 6/6/5 |
| TCP Memory range128 | 0.98054285 | 1.02268912 | 1.00370108 | 6/6/5 |
| TCP Write range128 | 0.97771070 | 1.02869608 | 1.02755900 | 6/6/6 |
| TCP Sync range128 | 0.98627966 | 1.01685867 | 1.01451783 | 6/6/5 |

**全部22个TCP case的T中位均下降，server CPU中位均上升。** P99有18格升、4格降，不能误写成所有P99都回退。Native小幅目标收益不能推广为TCP收益；广泛TCP反面及普通控制使精确head继续hold。没有已验证的代码布局、分支预测或环境漂移根因，不据源码余数表达式多少宣称机器指令成本已减少。

### AA、RSS、分配和正确性边界

126/126个AA指标中位全部合格，另19项单pair-metric越界原样保留；如Native range128 AA block0 P99=1.77977011、TCP right8/32KiB AA block3 T=0.84426542。它们描述波动，不额外算19项门失败，也没有AA扣除或删cell。所有840性能cell达到800ms，12allocation达到200ms，无cap、少于100样本或P99 resolution-limited；记录steal delta均0也不证明不存在其他噪声。Native性能样本52,191–5,318,470/格，TCP2,547–19,831个P16批/格。

Native20格after RSS中位17降、3升；GET/SET/mixed的配对差中位为+2/+48/+22KiB。120个AB配对before86低/33高/1同，after87低/32高/1同，配对差中位−92/−104KiB；两个arm中位相减则before/after均仅−28KiB（4954→4926、4956→4928），不可混用。TCP22格RSS中位18升4降。所有before/after/每cell增量和每对原值均在完整包；这些是进程驻留量，不是每行内存，也不能跨轮替此前候选解决RSS反面。

六格allocation的alloc/realloc/requested bytes全不变，512KiB左range与右index仍分别请求524,416/524,440B；realloc双方0的ratio保持null。**本候选没有消除Cow、大值临时复制或任何分配**，一对200ms只作成本诊断。

三份correctness均passed：Memory573、Write658、Sync658，共1,889协议观察，RESP2/RESP3及完整状态核验；两份durable correctness重开，另120个durable计时cell重开（AA48/AB72）。计时仍为读取和setup恢复，不是写吞吐或掉电实验，LTRIM只验正确性。Native/TCP P99按第8节分开解释；Native缺全bins，TCP可重算真实histogram和live-barrier CPU。TCP raw physical_wrap_verified/native_raw_bytes_verified仍false。

正式v4和独立checker均首次完整0错误；独立复核时有一个仅用于console展示的格式器猜错TCP RSS key导致KeyError，单独保留显示失败记录，没有修改数据、阈值或重新测量，不作产品失败。

[第六轮完整结果、42格中位/范围/方向、全部19项波动及身份/接合审查](position/README.md)随本次position归档提供。冻结主结果 `findings.md` SHA256 `219018151f91ac635d709fddaa5db25ba7dd98f3449bea14d08986ef337a0f63`，`detail.json` 为 `ce712d64f2d7c3af66336f56460f6056c043c1cf645b0c2c8994829f27630584`；独立报告为 `fa97aeacba4271b1cf5a08e38b117b77adffefb8ba4c2eb0c9e9c6026441a10f`。该相对入口随当前证据提交固定。

**决定：hold030bf898。** 源码hunk与某个公开接合点匹配，只说明可接合，不构成接受。保留代码、数学/正确性证据、Native收益及全部TCP/控制反面，交A按最终统一架构取舍，不自动叠到48e8或其他未接受链上。

## 7. 已拒绝的 TTL early 提案

另一个静态提案试图把单键物理 miss 的 `!requested` 提前到 hint / lazy-policy 读取之前。独立检查发现 `lazy_expiry_enabled()` 不是纯 load：`src/native/field_expiry.rs` 的 `paused(now)` 在暂停到期时可能用 CAS 将非零 `pause_until` 清零。跳过该调用会改变状态维护；在明确条件下结合墙钟回退，还能推出后续公开 getter 返回值不同。

该结论是源码可达调用链与状态转换反证，**没有运行产品反例复现**。B 已拒绝单键提案，不为它扩大或改写 pause 语义。snapshot-only 重排虽可能可交换，本轮也没有应用或另开完整研究。详细记录已随前四轮证据发布：[ttl-early-rejection.md](https://github.com/nazozero/nazo-state/blob/6daba5a8d9c08258137e7638086c111d64caa09a/research/pr158-session-b/20261211/ttl-early-rejection.md)。该文件已经存在于6daba5a8固定Git tree，不再标记为待发布。

准备阶段仅创建了 `/workspace/scratch/651d6a022ed6/nazo-state-b-expiry-early-study` 及本地分支 `research/pr158-session-b-expiry-early-benchmark-20261211`，停在旧研究原 HEAD，工作树 clean。**没有新 harness、workflow、manifest 改动、产品 patch、提交、推送或性能运行。** 该研究曾拟定的 **660 performance + 22 allocation** 从未执行，不计入完成总数。否定记录中“未创建新候选工作树/分支”指产品候选准备范围；本段补全了研究准备目录已创建的全局事实。

## 8. A 使用这些证据时的口径

性能实验使用完整默认服务的实际 core/service feature union，Rust 1.100.0、O3、LTO off、debug 0、CGU128。各阶段在同一绝对源码路径上分别构建冻结 ref，保留实际 features、profile 和源码/构建 receipt；不同 runner 的绝对吞吐不混池。

Native P99 是 **batch1 的完整 API 周期** histogram 上界。一个周期可能包含多个命令，例如正 pop 还包含真实恢复写；TCP P99 是 **完整 P16 cycle 批次**的闭环 histogram 上界，pop/mixed 等 case 可能每批 32 条命令。二者都不能除以命令数当成单命令 P99，也不能称开放到达负载下的排队 P99。 Native ZERO pop每周期1条命令，TCP pop_zero仍带实际ZADD恢复、每周期2条命令；计量口径不能互换。各研究的P99单位、batch/cycle含义及实际样本/cap必须分别保留。

Native CPU 包括驱动循环与完整响应检查；TCP server CPU 在原 ready/finished 边界单独采样，Rust client 和 adapter 成本另有记录。分配请求字节不是 live memory，也不等于所有复制字节。RSS/PSS 是完整进程范围，不能从局部分配下降推导全局 RSS 普遍下降。

列表与 TTL 的 TCP Write/Sync 计时区间为读取，持久化保障通过 setup ACK、完整状态核对及 SIGKILL/reopen 检查；不能称 Sync 写吞吐或断电恢复性能。所有功能、过期策略和原持久化协议均仍受相应精确源码及正确性门禁约束。

AA 是预声明漂移筛查，throughput/CPU 界限为 ±5%、P99 为 ±15%；它不是显著性检验或收益保证。最终取舍应同时看六对方向、普通控制、AA、样本/cap、持久化门禁和内存成本。A 的合成源码与原测量 ref 不同，需要保留最终 ref，并直接验证该组合；B 的局部研究不替代全局集成验收。

## 9. 接合与最终验收边界

截至2026-12-11 21:40:15 Asia/Shanghai（13:40:15 UTC），main为6b95449d、PR head为ff77e624且仍open/draft。逐字核对确认：PR的sorted_set.rs仍是3207旧实现，A集成1fb的文件与B的9282完全相同；[final-status.json](final-status.json)保留完整hash及来源。A的1fb两项实际CI成功这一事实不变，推进到PR及main→最终组合验收仍由A负责。B没有更新PR head或合并main。

当前交付选择是保留已进入A集成提交的pop；对ab91/3da/d11/67/6d/48e8/030各精确候选，按本报告及其独立反例维持相应暂缓或保留状态。后续若重构、拆分或改变编译/调用边界，需要直接对新精确ref验证，不乘阶段中位比、不删除普通控制、不用分配或RSS的某一正面抵销另一接口的明确负面。

原Clippy失败、parent-only preflight、VisitCase整理后的exact-tree CI、被拒绝的TTL early静态提案、全部cap/样本/AA异常与显示/检查器自身的误断都保持可追溯。位置算术产品正确、hunk可接合、产品CI通过、AA中位通过四件事，都不能单独推导“性能可采纳”。未知原因保持未知，本报告不声称全局帕累托最优或#158全部main回退已消除。
