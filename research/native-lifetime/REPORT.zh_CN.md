# 第五轮：原生借用、销毁责任与原子发布的共同边界

日期：2026-11-29。任务：[#33](https://github.com/nazozero/nazo-state/issues/33)。
独立分支：`research/33-native-lifetime-round5`。本目录只增加第五轮研究；父研究目录
与 main 保持不动，未合并主分支。

源冻结状态说明：C1–C3数据和审计已经完成，C4构造已实现并通过审查；C4性能测量
尚未执行。本报告会在该轮数据审计后补齐最终结果，恢复入口始终为RESUME.md。

本轮从完整原生对象路径重新推导：查找必须读真实的键和 Value，旧借用可以跨越
替换、删除与布局变化，成功提交必须同时交代旧布局和原生分配的后续责任，最终
清理也必须收费。没有把标量原子实验的收益外推成原生状态引擎的收益。

## 1. 恢复的输入与这次改变的问题

父检查点为 `f0c662d9da699985c03b158c7d0ae39c21e8d9f7`，父亲的父成果是 #25 C11
`35379f847c97405391c0cd38ada2b287a19476a8`。原始 Q 输入固定在 #34 C9
`1778a60935b851e463d02cc05b3a7b50d20b8fd3`。后来只读审查了另一研究员发布的 Q R2
`eebc84266b024631b0f0bb3d098c53e8f38a846f`，没有读写其未发布工作或运行其基准。

已完成的父测量没有重跑。父报告已经清楚指出：registry 的 RwLock 与 Arc 已经
提供了原生桥接需要的安全性与原子性，其外层再叠 Local Seal 不能算作突破了这些
成本。本轮因此把研究对象改为原生准入、共享存活、唯一销毁责任和条件发布的共同
协议。[父报告](../hardware-local-seal/REPORT.zh_CN.md)、[恢复记录](RESUME.md)。

## 2. 统一的对象：成员关系、借用权限和唯一责任

把原生对象 `o` 定义为一次非零 Entry 分配的身份，不能用“相同键”或可复用的数值
地址替代。每个不可变 View `v` 有精确支持集合 `S(v)`，表示该 View 的完整查询权
可能访问哪些原生对象。一个身份有三种不同关系：

| 关系 | 表达的事实 | 可以变化而不移动原生对象 |
| --- | --- | --- |
| 成员关系 | 哪些已发布 View 包含它 | 可以，多个历史 View 可共享一个身份 |
| 借用权限 | 哪些 Root/Entry guard 还可能读它 | 可以，同一槽可以缩小权限 |
| 销毁责任 | 谁必须最终析构或交出拥有的 `(K,V)` | 可以，但责任必须恰有一份 |

设仍有权限的 Root 为 `H_R`，单对象权限为 `H_E`。已准入借用的支持为

\[
H=\bigcup_{v\in H_R}S(v)\;\cup\;H_E.
\]

回收除了需要 `o∉H`，还必须关闭新的相关准入，确定唯一责任，并建立最后一次访问
先于析构的内存顺序。这不是要求真的建立一张完整关联矩阵；它给出了各种实现必须
提供的证据。引用计数、区间、追踪和本轮的边证据可以用不同方式维护这些关系。

本轮 API 的关键限制是：新 View 只能继承**它实际 CAS 的 expected View** 中的
对象，或添加新分配。已经移除的身份不能重新进入后继 View。重新插入相同键创建
新身份。这个限制使一个身份在成功发布序列中的成员关系连续；它没有禁止动态键集、
删除、扩容后的新布局或多个写者的并行准备。

成员区间和精确旧版本回收已有充分先行研究；本轮不将这个集合事实本身称作全球
原创。[兼容性推导](theory/COMPATIBILITY.md)、[近邻文献](sources/EDGE_PRIOR_ART.md)。

## 3. 一个 CAS 同时发布目录并移交前驱链

最小 View 保存按 cached hash 排序的不可变描述符、前驱指针及相应生命周期元数据。
描述符只复制指针与 hash，原生 Entry 中的 `K,V` 不要求 Clone。本次提交的 Hash/Eq、
私有分配和 fallible staging 在 CAS 前处理；CAS仍可冲突，后续回收Drop仍可panic。
成功 root CAS 把新目录与它的前驱链同时交给
Domain；失败 proposal 仅销毁自己的私有分配。

这消除了“发布已经成功，但写者暂停在稍后 retirement enqueue 之前”的独立交接
步骤。它没有证明该窗口在所有旧算法中都会丢失所有权：暂停写者也可能私有地保留
责任。这里的具体收益是，成功发布之后，collector 已经能沿已发布前驱链发现它所
需要的完整责任，无需原发布者再醒来完成入队。

读者先读 root、SC 宣告 Root、再 SC 确认 root。确认相等才可以解引用，并使用
**确认 load 获得的指针 provenance**。即使 allocator 发生地址 ABA，也不能用
最早那次已经失效的分配 provenance 冒充当前对象。

独占 collector 也取得受保护的 cut root `r`，再用一次原子交换拿走 `r.previous`
以下的链。no-resurrection 保证，对截至 cut root 已成功发布过的身份，任何后继
root 对这些身份的支持都包含在 cut root 的支持之内。这里不是按实际分配时间划分：
cut前私有分配、cut后才首次发布的新对象不属于这个祖先候选集。原追踪变体因此
只需标记 cut root、已知受保护
历史 Root 与精确 Entry，而不解引用未知或尚未验证的 hazard 地址。

“单个 root hazard”本身并不会自动保护任意子对象；上述支持定理与唯一 Owner
分配正是必须补上的桥梁。[证明与反例](theory/LIFETIME_CUTS.md)、
[C1 独立审查](theory/INDEPENDENT_REVIEW.md)、[实际 Rust](prototype/src/lib.rs)。

## 4. 同槽缩权与 Release：完整布局借用变为单对象借用

点查询先在完整 Root 保护下解析布局、定位 exact key，然后在**同一个原子槽**中
把 Root 改为 Entry。之后返回的 guard 只能访问该 Entry 的键和值，不能再回看旧
目录。这样旧目录和其他旧对象可以结束生命周期，而返回的原生借用继续有效。

若先清 Root、再在另一个槽宣告 Entry，扫描可能同时漏掉两者；模型保留了该失败
历史。API 权限也必须随之缩小：保留任意历史查询能力却只宣告一个对象是不成立的。

默认控制使用全 SC。C2 的 `release-narrowing` 只将同槽 Root→Entry 与最终清除
降为 Release；初始 Root 宣告、确认、CAS、collector 扫描与槽占用仍为 SC。
证明包含两部分：SC 准入给扫描建立不得退回准入之前状态的 coherence 下界；扫描
若观察到 Release 缩权或退出，其 Acquire 语义导入最后一次相关访问。只用 Release
准入、Acquire-only 扫描或 Relaxed 退出均不自动满足这组论证。

Rust 1.100.0 / LLVM 23.1.5 的实际 x86 二进制中，成功点读从三次内存 `xchg`
降为一次，完整快照从两次降为一次；真实原生读取仍在。这里仍有一次读者宣告 RMW，
不是无写读路径。HP 的准入、退出和基本优化是先行技术，受审查的是它与本轮同槽
权限解释及 cut 的组合。[顺序证明](theory/RELEASE_NARROWING.md)、
[C2 源码审查](theory/C2_REVIEW.md)、[实际汇编收据](results/c2-assembly-audit.json)。

## 5. 删除与取回原生所有权

`remove_owned` 消耗一个受保护 snapshot，成功 CAS 后返回不可复制的 Removal
ticket。ticket 仍是该 Entry 的借用权限，同时具有请求唯一 Owner 的能力。
`try_recover` 先进行普通 collection，再检查其他 Entry 和已知旧 Root 的支持；
只有其他权限都不再覆盖目标身份，并已取得其唯一析构责任，才能清除 ticket 并还原
拥有的 `(K,V)`；无关的 Root 或 Entry 权限无需结束。

旧 View 可能继承过目标，即使它不是出生 View，也必须阻止取回。重新插入相同键的
新对象不阻止旧对象取回，因为它们是不同分配身份。错误 Domain 的 collector 不能
消费另一 Domain 的 ticket。冲突不会发出 ticket；`Missing` 只说明被消费的那份
snapshot 不含目标，不伪装成一次额外 current-root 验证。

这保留了旧 `&T` 的 Rust 语义。只要真实旧借用还在，就不能同时交出允许任意移动、
修改和析构的独占 T。这个权限冲突是语义必要条件；当前采用两遍扫描及线性 inventory
搜索，则只是可以继续改进的实现选择。内层 Box 缓冲可保持原地址；取回后外层 `(K,V)`
按普通 Rust 所有权规则移动，不宣称 Pin 或所有机器字节都从未复制。

任意用户 Drop 也会执行。回收先恢复保留状态再调用它；析构 panic 是成功提交之后
的错误，不能把已发生的删除说成回滚。C1–C3的Domain独占析构发生panic时有记录
的泄漏边界。C4改为先把全部责任放进RAII batch，并测试单次普通unwind下的精确
清理；这仍不是任意进程终止、分配失败或双重panic的恢复承诺。
[所有权证明](theory/OWNERSHIP_RETURN.md)。

## 6. 发布边的精确删除支持

令成功发布序列为 `v₀,v₁,…`，`Bᵢ` 为新鲜出生身份，定义

\[
D_i=S(v_{i-1})\setminus S(v_i),\qquad
S(v_i)=(S(v_{i-1})\setminus D_i)\cup B_i.
\]

no-resurrection 立即给出 `o∈Dᵢ ⇒ ∀j≥i, o∉S(vⱼ)`。一旦这条发布边已由 cut
消费，D 中的对象已经有永久缺席于 cut/current/后继支持的证据。collector 不必
每轮重建整个 current 的存活集合，也不必扫描所有仍活着的 Owner。它只对死亡候选
检查 Entry 权限与仍拥有的历史 Root 的精确成员关系。

C3 把这个省略落实到 `edge-support` feature：D 存在 View 中，collector 保存待办
death 和地址到 raw Owner 的索引；出生 View 无人持有时才把 Owner 交进索引。
death 和 Owner 到达可以先后不同，前者不能因为后者尚未到达就消失。

每条边只能消费一次：cut root 的 `previous.swap(null)` 返回非空才消费它的 D；
新拆下链走到旧 null 边界就停止交付相应 D。旧 View 中虽然还残留 removed 指针，
它们已经不再是活的交付义务。重复交付或 owned return 后遗留 death，都会在地址
复用后误删新对象；独立模型给出了具体失败步骤。

历史成员查询按稳定 cached hash 找范围，再比较精确指针，不读取 native Key。
其成本是 `O(log N + collision fibre)`，不能在完全哈希碰撞下宣称恒为 `O(log N)`。
同一身份跨历史 View 的 hash 必须不变；Q 更换路由几何或 tag window 时不能直接
把变动的局部标签拿来代替这个身份坐标。

这个构造转移了成本，没有消灭信息。removed Vec 的 header/分配、Owner 索引维护、
pending death 保存、历史成员查询和最终 Drop 都被计费。长持有大 Root、批量死亡
及全哈希碰撞可能使逐候选查询比线性标记更慢。受限的信息下界也仅说明：如果任意
从 N 个对象删除 d 个，且回收器不读后继支持又必须精确回收全部死亡对象，其他信息
必须区分 `binomial(N,d)` 种集合；它不推出每对象一次 RMW 或一次额外分配的下界。
[完整推导](theory/EDGE_SUPPORT.md)、[独立代码审查](theory/EDGE_REVIEW.md)。

### 6.1 继续重推：删除证据也可以承担唯一销毁责任

C3 的 Owner 哈希表不是上述信息定理要求的东西。C4 进一步改变所有权表示：在公开
操作边界，将所有仍由 Domain 拥有的原生分配写成带重数的精确分区

\[
\mathcal A_D=S_{\mathrm{current}}
\uplus\!\biguplus_{i\in J}D_i\uplus C.
\]

J 是尚未消费的拥有边，C 是 pending death。成功 CAS 把继承身份的责任整体移给
新 current，将被删除身份的责任移给新边D，把私有新身份移进 current。历史 View
只保存借用描述符，**不再保存出生 Owner 向量**。collector 的有效 D 因而同时是
永久缺席证明与唯一销毁责任，无需另一个 Owner 索引。cut bundle 和临时析构 batch
还必须计入内部步骤的分区，不能把这两段责任迁移藏在函数边界之间。

这已经实现为独立 `edge-ownership` feature。发布前先完成所有任意用户操作，
用 ManuallyDrop 屏蔽暂存 raw Owner 的自动清理；CAS 失败显式清理私有对象，成功
则只清本地 Vec 长度并释放其元数据。模型实际找到：成功发布者尚未执行这段清理
时，其他写者与 collector 已可回收它刚发布的 View，甚至新 Entry。因此成功分支
不能再读 proposed View 或 pointee。CAS 前屏蔽是一种易审查的充分构造；真正的
必要条件是成功之后没有可达路径再执行这些私有 token 的 native 析构。

可回收D先变成临时 `Vec<Owner>`，恢复持久状态后才执行用户 Drop。若只把D放进
裸 Descriptor Vec 后逐个直接析构，第一次 panic 就可能丢失剩余责任。Domain
最终析构也先枚举 current、未消费的拥有边和 pending，组成 RAII batch；已消费
历史 View 的D不能再读成拥有责任。取回所有权则直接消费唯一 pending D。

独立模型检查25,361个状态、89,493条转移与189个最终Domain枚举，未发现正向
违反；27项原生测试在SC/Release两配置通过。模型的准入是已验证的抽象grant，
不替代逐槽扫描、内存序和Rust别名论证。retirement record承担回收责任与一次性
retire在HP文献中已有明确先例；本次具体改进是消去C3不必要的独立出生库存，而非
宣称发明新的全球回收类别。[分区证明](theory/OWNERSHIP_PARTITION.md)、
[C4 独立代码审查](theory/PARTITION_REVIEW.md)。

## 7. 已确定的硬件事实：顺序与放置都必须走完整路径

全部代码统一 Rust **1.100.0**、Edition **2024**，LLVM **23.1.5**；基线 ArcSwap
固定 **1.9.5**。共享 guest 报告 Xeon Platinum 8573C，暴露9个逻辑 CPU，绑定
结果成功；未证实物理核独占或 NUMA。此次 self-only cycles PMU probe 返回
`ENOENT(2)`，不能从墙钟或汇编猜测 LLC miss、RFO、HITM 或真实一致性流量。

比较采用相同的 immutable sorted-hash directory、完整键相等、非 Clone 原生
payload、真实冲突更新。点读的 ArcSwap 对照也将 Root 权限缩为所选 Entry 的 Arc；
整快照则保留整个 Root。只减少读者权利的方案不能冒充同语义更快。每次更新仍复制
O(N) 元数据，这个比较不能自动推广到 hashbrown 一类原地 mutable map。

### 7.1 C1：先保留失败证据

C1 从固定 `eaf4386f2fa3b5464b5caf9ff39373c3ba1d147b` 执行576个进程，保存
1,728条原始记录。64B、1W/0R 的窗口吞吐倒数在8/64/1,024键分别为候选约
633/2,457/15,718ns，ArcSwap约381/1,933/30,040ns。4KiB、小表的候选出现严重
退化：8/64键约18,734/21,429ns。部分最终 drain 很大，8键64B 的一个条件中位
final drain 为55.42ms；这些窗口速率不能叫完成全部清理的端到端速率。

C1 数据曾在 GitHub 上传时因文本换行转换使 CSV 字节 hash 不匹配；原字节已恢复
并在 `fe55efb4384404f890d3439da1e720752330c47c` 验证。没有改任何数值，运输失败
记录保留在 [transfer-audit.json](results/transfer-audit.json)。全部正反结果见
[C1 审计](sources/C1_MEASUREMENT_AUDIT.md)。

### 7.2 C2：减少读侧 SC store 的真实收益有限且可测

C2 的144个进程使用固定 `3735ee5edc9f3f38eb509809f3f60a2baf134159`，三轮，
吞吐与延迟分别执行1秒。下表是1R/0W，64B payload；ns/call 是该单读者吞吐的
倒数，范围是三轮完整 min/max，不是置信区间。

| 完整读取 | SC ns/call | Release ns/call | SC / Release P99.9 ns |
| --- | ---: | ---: | ---: |
| 8键点读 | 36.365 [35.780,41.120] | 28.710 [27.451,38.599] | 199 / 152 |
| 64键点读 | 39.672 [39.134,40.719] | 34.664 [34.205,34.980] | 238 / 203 |
| 64键整快照 | 143.143 [140.127,238.557] | 140.699 [135.081,141.456] | 1832 / 1826 |

点读有受限改善，整份快照只改善约1.71%的中位吞吐倒数。3R/1W 饱和时 Release
读吞吐中位较高，但一次低轮仅20.796M/s，低于全部三轮 SC；P99.9 为918ns，
SC为909ns。降低两次 RMW 不保证整体尾部也赢。名义100k写/s 的实际速率不同，
不能拿同一 offered target 当作完全相同实际写压。[C2 完整审计](sources/C2_MEASUREMENT_AUDIT.md)。

### 7.3 C2：背景回收的病理不是已证明的语义下界

`inline64` 让唯一写者每64次成功更新执行一次原 collector。以下为4KiB、0R/1W，
**成功写次数除以包含最终 drain、验证和 Domain Drop 的完整区间**，单位千次/s。

| 键数 | 候选 background | 候选 inline64 | ArcSwap | RwLock+Arc |
| --- | ---: | ---: | ---: | ---: |
| 8 | 82.391 | 1755.156 | 2463.886 | 3029.317 |
| 64 | 60.919 | 975.139 | 623.363 | 673.446 |

64键下存在完整路径优势；8键仍输。与此同时，8键 inline64 写 P99 为7,361ns，
ArcSwap579ns、RwLock444ns；64键也有 P99 反向结果。批量回收会把费用集中在
部分写操作中。放置和批量大小一起变化，不能唯一归因于 allocator 的远端释放。
CPU也记录在案：64键每次完成写的进程CPU中位约1,087ns，ArcSwap1,698ns，
RwLock1,587ns；这是包括进程设置的归一化值，不是单个指令或回收线程CPU。

另四个生命周期进程每个创建并最终析构2,112个原生对象。64个当前对象持续替换后，
四个旧单对象借用对应68个存活对象，一个旧完整快照对应128个；同语义 ArcSwap
有完全相同的保留界。触碰64MiB压力和释放对象后，RSS并不立即随逻辑 live 数归零，
所以这里证明了权限与析构合同匹配，没有宣称额外 RSS 优势。

## 8. Local Seal、有限残差与动态 Q 应怎样连接

原生存活关系是幂等集合并：同一个对象被两个 Root 支持，不意味着两次支持可以
相消。若把这个并半格映到加法群并要求保持运算，则 `f(S)=f(S∪S)=2f(S)`，只能
得到平凡映射。因而不能直接把有限残差的 XOR 消除规则当成 native liveness 规则。
这不排除带额外见证的编码；它明确了两种证明各自负责的事实。

Local Seal/Release-prefix 继续负责固定 footprint 内的解码一致性、覆盖和安装
顺序；本轮协议负责构成该解码的物理分配在何时可以读取或结束。动态 Q 的保护单位
应是查询的**完整解释闭包**：容量、origin、路由、否定证书、完整键、pointer-order
解码与 overflow 关系。payload 地址稳定不保证键与 payload 的中间配对正确。

固定 Q R2 的 owner-address 排序可条件性地用 nonowning Entry handles 实现；
但其顺序代码中的 `mem::replace(V)` 和可变 owning `Node.next` 不能直接在历史
View 之间共享。最小可审查的适配是每个 View 私有完整 Q metadata，替换值产生
fresh Entry，overflow 关系也属于该 View，最后一次 root CAS 发布整个解释闭包。
本轮审查了这个适配需要满足的条件，**没有实现或测量完整并发 Q**。

区域可以条件性地成为独立生命周期身份，并纳入同样的支持与唯一责任协议。split
用新区域B/C替代A、独立分配的原生 Entry 全部保留时，可只宣布A的 region death；
投影成 Entry 权限且没有其他 Root/region 权限仍覆盖A时，才可结束A的描述符寿命。
若 Value 内联在A中，其借用仍依赖A，不能把内部指针误当成独立分配来提前释放A。

本轮新路径没有有限 generation 字段，身份与一次性边消费代替数值回绕协议。
这不是证明父31位 packed generation 可以安全原地 wrap。另一种有条件的续用是
耗尽前结束旧区域更新，发布新分配区域并保留旧区域给旧 guards；旧 writer 协调、
重建费用和完整解码仍需证明。[Q 固定成果兼容审查](theory/EDGE_REVIEW.md#9-bounded-compatibility-note-for-qs-published-r2)。

## 9. 冲突写者、事务与同步持久化的边界

写者现在能并行做 Hash/Eq、分配及私有布局准备，没有 registry 写锁，但成功提交
仍经一个 root CAS 排序；不相交写集合也可能因为 root 相同而冲突。这是本构造的
真实瓶颈，不是所有并发算法必须有全局单字瓶颈的普遍下界。

多键变化在一个 View 内条件发布，因此旧/新成对状态可被完整 snapshot 原子观察。
多个独立 root 的分别正确性不能直接组成跨 root 事务：先发布A再发布B，仍可能
观察到新A/旧B。需要共同 commit witness、具有完整解码的 descriptor 或经过证明
的全读集合验证。任意有外部副作用的 FnOnce 也不能在 CAS 失败后偷偷重跑。

同步持久化还有另一条必须可恢复的决策边。两个写者从同一root准备不同后继，即使
两份完整 intent 都已sync，也只有一个 CAS 能成功。若崩溃后的介质只留下两份
intent，没有赢家决定，那么“谁赢”的两个历史具有相同介质，却要求不同恢复结果。
重放最后完整intent会可能应用一个明确返回冲突的操作，或丢失已确认的赢家。

这个反例否定的是该具体“先同步所有提案、再只在易失内存决定赢家”的协议；它不
排除持久化root/决定记录、预定序、帮助完成或明确不确定结果合同。堆地址也不是
重启身份。所有 Value 的可恢复表示和完整键关联必须先于 durable acknowledgement
准备好。本轮没有把 native heap 回收当作日志sync，也没有完成同步持久化引擎。
[持久化不可区分反例](theory/COMPATIBILITY.md#4-synchronous-persistence-needs-a-durable-decision-edge)。

## 10. 证据强度与下一判断标准

所有结论分开记录：集合/顺序论证，有限模型，Rust 原生行为测试，实际机器码，
共享 guest 完整路径测量。有限 Python 模型不是 Miri、Loom、GenMC 或完整 Rust
弱内存/别名证明。不同阶段的源以固定 commit/hash 区分，不拿较新的代码冒充较早
数据的被测源。

HP、Era/interval reclamation、不可变 roots、MVGC range tracking、精确旧版本
回收以及 CDPT 都是必须面对的先行成果。尤其不能把去掉某些引用计数更新或使用
死亡区间本身称作原创。本轮评价的是具体的无数值代际前驱cut、同槽权限缩小、原生
Owner移交和发布边证据组合；没有全球优先性结论，也没有移植其他论文的进展或空间
上界。[原始文献审查](sources/PRIOR_ART.md)、[MVGC 对照](sources/EDGE_PRIOR_ART.md)。

真正仍需突破的是：共同根造成的冲突和O(N)目录重建、长旧Root支持查询、动态Q的
完整解释闭包、可恢复的多写者持久决定，以及在可用PMU/可证实隔离硬件上的复验。
一个成本只有在明确模型中被证明必要，才能叫根本限制；索引、全量标记、每对象Arc
或某种回收放置的开销，都不能仅凭现有实现慢就宣布不可避免。

API边界也保持明确：存储期间Key的Hash/Eq所依赖状态应保持稳定，且相等键产生
相等hash；snapshot固定的是View的
键与Entry关联，Value自身通过内部可变性暴露的修改由其自己的同步合同负责。当前
guard不能跨线程发送，participant数固定，collector为唯一拥有者；分配、用户Drop
和完整回收路径没有被宣称lock-free。若将来让Local Seal在同一个已发布区域内
改变原生支持集合，就已超出本轮不可变支持前提，必须重新证明责任转移与解释闭包，
不能直接把两个各自正确的协议串接后就宣布组合完成。
