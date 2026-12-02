# Nazo-State 的哈希与寻址成本
### 冻结基线 1be418ac · 独立研究 · 2026-12-02

## 工程裁决

保留现有通用默认路径：每个 Store 拥有随机化的 `RandomState`，普通读对查询做一次哈希，同一摘要用于分片和 SwissTable 定位，完整 `Eq` 确认身份。没有一个被审查的替换算法同时获得了与此基线等价的安全性、原生类型支持、跨平台能力和完整引擎收益证据。**本轮有资格成立的突破，是在明确的输入结构或表容量下减少重复工作。**

| 问题 | 本轮证据 | 裁决 |
|---|---|---|
| Kevy 的快路径是否值得移植为默认 | 多分片字节读取使用专用的确定性字节散列。历史插桩计到一次公开读取有两次求值。替换成随机算法同时改变密钥读取、两次散列及表内位置。 | 保留为实际竞品对照。无法把整机差额全部归于哈希，也无法据此降低默认安全合同。 |
| 不同键共享长前缀，能否保留完全相同的结果并少算 | 对 `(&[u8], u64)`，用原实例的标准哈希器吸收真实前缀，复制状态后吸收各自后缀。单调用者 256 B × 8 的吞吐比为 2.789，线程 CPU/op 比为 0.358。16 B × 1 的吞吐比为 0.868。 | 显式共享前缀有条件的完整嵌入式读收益；不能据此改变普通读或推广所有自定义 Hash。 |
| 记录中能否少存哈希信息 | 固定 hashbrown 的表内定位只消费初始桶和 7 位标签。在 64 位且单分片桶数至多为 2²⁵ 的模型中，两者可无损编码进 32 位。真实 Store 中五种布局有两种节省 65,536 B/8,192 桶，另三种节省 0 B。 | 数学结论和有限工作量的布局结果成立。通用 64 位实现仍保留完整 resident hash；32 位目标有独立的代数结果，缺少该目标的实机运行。 |
| 是否已经找到全局最快方案 | 现有完整引擎排名会随键型、负载、计时和 CPU 改变。本轮新测覆盖的是嵌入式 Memory 的一条结构化读路径，以及一项布局对照。 | 不能给出通用最快算法、稳定尾延迟或对三家竞品的全面领先资格。 |

唯一生产基线为 `1be418ac11b1df90e8291968b74f0a56ea16e70f`，Git tree 为 `49da43ea27af7ff8d52f6f99ac9e63eba270571a`。`Cargo.lock` SHA-256 为 `9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02`。实验只在隔离副本进行。所有新增工程证据均来自本轮实际运行，历史原始行的重新计算单独列出。仓库主线未改动。[基线提交](https://github.com/nazozero/nazo-state/commit/1be418ac11b1df90e8291968b74f0a56ea16e70f) · [锁文件](https://github.com/nazozero/nazo-state/blob/1be418ac11b1df90e8291968b74f0a56ea16e70f/Cargo.lock)

## 一次普通查询实际支付什么

在冻结版的 `Store::read`，`prepare_read` 调用 `hash_builder.hash_one(key)`。路由公式为 `((h >> 32) as usize) & (S-1)`。默认 S=256，允许 1 到 65,536 个二次幂分片。随后在选中分片取共享锁，`HashTable::find` 用查询哈希筛候选，借用键执行完整相等比较；有到期时间的命中再读钟，回调借用当时仍有效的值。查询无须复制 K/V，字符串组成的键仍需读取其 Hash 选择的输入。已有 `PreparedRead` 缓存整个查询的 hash 和分片引用，下一次继续检查最新值和 TTL。它的查询及 Store 身份受借用生命周期约束。[普通读和分片](https://github.com/nazozero/nazo-state/blob/1be418ac11b1df90e8291968b74f0a56ea16e70f/src/store.rs#L159-L271) · [构造句柄](https://github.com/nazozero/nazo-state/blob/1be418ac11b1df90e8291968b74f0a56ea16e70f/src/store.rs#L375-L389)

记录同时保存完整哈希，供增长、缩容、批次预留容量以及失败回滚中的重新插入使用。记录已在所属分片里，重定位的任务只剩表内寻址。插入或删除可以使已保存的桶索引失效。对动态读，先归并相等查询再按分片顺序拿锁；对不同写键，暂存的完整摘要和 `Eq` 参与查重。缩减常驻记录里的路由信息，不需要截短这些刚计算出来的查询或批次摘要。[引擎设计](https://github.com/nazozero/nazo-state/blob/1be418ac11b1df90e8291968b74f0a56ea16e70f/docs/design.md) · [批次预留与回滚](https://github.com/nazozero/nazo-state/blob/1be418ac11b1df90e8291968b74f0a56ea16e70f/src/store/batch.rs)

一次读的物理工作包括用户 Hash 的数据依赖、散列的加载和混合、分片锁的共享状态、控制字节探测、键比较、可选的截止时间判断以及回调。一条依赖链上要等待上一步的地址；可并行的加载、乘法或 AES 指令则可能重叠。长输入的 GB/s、单条指令吞吐和端到端 ns/op 衡量不同的东西。锁所在缓存行的竞争及值本身的访问会改变整机临界路径。本轮没有 PMU 归因；证据表把源级轮数、CPU 时间、分配字节及延迟各自保留。

## 哪些是可证明的下界

**身份。** 正确性只要求相等对象在同一散列器下得到相同摘要。常量 Hash 配合完整 Eq 仍然能给出正确字典结果，代价是查找可退化为线性。反方向也成立：只要键域大于摘要域，两个不等键必然可能碰撞，不能凭摘要判等。对任意 `K: Hash + Eq`，引擎所能观察的是用户的 Hash 调用和 Eq 关系；对象内存、填充、地址、被 Eq 忽略的字段均不能充当通用字节表示。借用查询必须与自有键的 Hash/Eq 一致。对可变长字段，还要保留类型采用的长度或终止标记。已经丢失在用户 Hash 输入表示里的区分信息，下游的混合器无法恢复。[Rust Hash 合同](https://doc.rust-lang.org/stable/core/hash/trait.Hash.html) · [Rust Borrow 合同](https://doc.rust-lang.org/std/borrow/trait.Borrow.html)

**分片、起始桶、候选标签。** 令分片数 S=2ˢ，每片桶数 B=2ᵇ。冻结 0.17.2 的 h1 取低位，H2 取目标机 `min(usize::BITS,64)` 所覆盖字长的最高七位。令 A={32,…,31+s}，L={0,…,b−1}，T={w−7,…,w−1}。若要求逐位复现当前三个输出，且输入哈希可取所有 64 位值，就有 2^|A∪L∪T| 种可能输出。一个没有其他信息、单独表征这三个输出的固定宽编码，至少需要 |A∪L∪T| 位。已知分片后，单独复现表内输出只需 |(L∪T)∖A| 位。忽略已有分片信息时，则取 |L∪T|。证明只需翻转集合中任一坐标就会改变至少一项输出，投影这些位又是达到下界的构造。若已有控制字节可供读取、位置本身承载信息或允许重哈希，需重新计算信息与访存的交换关系。[hashbrown h1](https://github.com/rust-lang/hashbrown/blob/838464314d0fac9e797c9dc1da99e5a4c07c54ae/src/raw.rs#L58-L76) · [H2](https://github.com/rust-lang/hashbrown/blob/838464314d0fac9e797c9dc1da99e5a4c07c54ae/src/control/tag.rs#L35-L49)

例如 64 位、256 片、每片 8,192 桶时，当前路由三项需要 8+13+7=28 个不同输出位；已知分片后为 20 位。这个数字是输出坐标数，不能用来给秘密种子、完整安全哈希输出、开放键空间的键身份或所有未来容量设限。64 位下只要 b≤32，默认分片位与起始桶位分离；超过时开始重叠。32 位下 H2 实际取位 25–31，增长到 b>25 会与起始桶重叠。由此可见，同一哈希被消费两次不一定增加信息量。

**分布与额外相等比较。** 若一次实际探测检查 m 个已占用、真实键与查询不等的槽，在条件化于探测位置后，标签仍独立于查询且均匀，则额外 Eq 的期望为 m/128；用 t 位标签时为 m/2ᵗ。在该模型下，希望这一步的额外比较期望≤ε，需要 t≥⌈log₂(m/ε)⌉（若右端为负则取零）。这是期望，不能限制尾部；条件相关、负载因子、删除标记、热键及命中提前停止都会改变实际 m 或条件匹配概率。对于固定且先于选盐确定的 n 个键，在理想均匀 64 位函数模型下，完整摘要的期望碰撞对数为 n(n−1)/2⁶⁵；它与表里两键落到同一个初始桶或分片锁的事件不同。两次独立抽样路由到同一片的概率为 Σpᵢ²，pᵢ 是该负载落到片 i 的概率。真实请求重复某个热键时，随机化不能把同一个键拆到多个片。历史 H2 原始行也显示，全域缺失每千次多约 62.584 次 Eq，热集命中观测到 0 次额外 Eq。

**安全与必需混合。** 通用哈希族的成对碰撞界描述在秘密选取前固定输入的概率；能根据查询反馈改选下一键的对手需要另行分析。雪崩率、SMHasher、随机 seed、使用 AES 指令都是性质或实现细节，单独一项不足以证明相同的自适应防护。基线以 Rust 标准的随机化抗 HashDoS 为准，不要求把 SipHash-1-3 当作已经证明的随机函数，也不要求候选必须是同一家族。若逐位保留实际哈希和可观察的路由、且秘密状态仍只属于实例，便可以在相同输入域中避免重新为一种全新原语主张安全；新增 API、状态暴露、比较语义和新侧信道仍须审查。[标准库 HashMap](https://doc.rust-lang.org/std/collections/struct.HashMap.html) · [Carter–Wegman](https://research.ibm.com/publications/universal-classes-of-hash-functions--1) · [SipHash 原论文](https://eprint.iacr.org/2012/351)

**物理下界。** 如果目标函数对输入的每个位置都可能敏感，且没有已认证的中间状态、稳定句柄或辅助索引，任何精确计算在相应的最坏输入上都必须取得足以区分这些输入的信息。对要求逐位置敏感的全输入扫描可用对抗的未读位置或函数证书复杂度证明；不能仅从“每个位置在某些输入上重要”推出对所有函数、甚至每个输入都要读全长。对具体的标准 SipHash 流，固定实现逐块吸收整个 Hash 流。可复用的信息已经随稳定前缀进入同一个密钥状态时，每次重读这些前缀字节就失去了必要性。这些结论没有给出对任意哈希的最低轮数、乘法数或 CPU 周期。安全强度、多核竞争、字长、布局与输入分布共同影响最优实现。

## 新实验一：在同一个标准哈希流中复用真实前缀

实验键为两个原生字段 `(&[u8], u64)`。普通路径通过元组 Hash 依次吸收字段。隔离副本中的显式句柄用该 Store 的 `build_hasher()` 对前缀执行同一个 Hash，包括切片长度，保存尚未终结的标准哈希器状态；每次克隆状态、吸收一个后缀并终结。之后走原 `PreparedRead::read`，照常计算分片、取锁、查桶、比较完整键、判 TTL 和进入回调。精确等价来自执行相同构造器及相同字段操作序列，包含部分块和长度计数器。不能用已经 `finish()` 的 64 位结果代替可续算状态。实验不向调用者开放任意预计算整数或可迁移到其他 Store 的句柄。

设一次前缀处理成本 P，一组内共享 r 次，每次复制的边际成本 C，另有分组及句柄构造成本 H。在后缀、终结、表内查找以及 Eq 不变的加性近似里，净省约 (r−1)P−rC−H。这个模型用于说明收益的符号和摊销来源。编译器、锁、缓存和两个字段的部分 Sip 块会影响实际成本，阈值由真实路径决定。#86 的已结研究只缓存第一个长度值后的状态，每次仍完整吸收每个键的业务字节。本次缓存的是显式结构键的真实业务字节，后缀在组内逐次提供；现有整键句柄要求预先拥有整个稳定查询。

**设计。** Rust 1.100.0、AMD EPYC 9V74、Linux x86-64、单调用者、256 分片、4,096 条驻留记录，16 个前缀，每个有 256 个驻留后缀；查询按 50% 命中/50% 缺失并交替。两个读入口在同一 ELF、同一随机盐、同一表上使用同一组查询。源前缀与查询前缀的内容相等，来自不同分配。每个长度/复用次数，每进程 12 组正式交替配对，每臂每组 262,144 查询，预热另列，六个进程分别创建随机化实例。表和查询日程已建好，每组句柄构造计入。每进程先按配对求比，再在六个进程上取中位；不把同进程内重复当作独立机器。CPU 指 Linux 线程 CPU。可复现包保留频数直方图、热身、试运行、首次构建诊断、六进程原始行和实际 ELF。

| 前缀字节 | 每组查询数 | 吞吐比，前缀/普通 | 线程 CPU/op 比，前缀/普通 |
|---:|---:|---:|---:|
| 1 | 1 | 0.956 | 1.046 |
| 1 | 8 | 1.139 | 0.878 |
| 1 | 32 | 1.171 | 0.854 |
| 16 | 1 | 0.868 | 1.152 |
| 16 | 8 | 1.232 | 0.813 |
| 16 | 32 | 1.274 | 0.785 |
| 256 | 1 | 0.970 | 1.031 |
| 256 | 8 | 2.789 | 0.358 |
| 256 | 32 | 3.574 | 0.280 |

256 B × 8 的普通/前缀线程 CPU 中位分别为 90.31/32.29 ns/op，独立进程 CPU 比范围 0.353–0.364。另设全量逐笔计时，每臂每进程 1,048,576 个观测，句柄构造归入组内首笔。P50/P95/P99/P99.9 的配对中位比分别为 0.500/0.933/0.716/0.755；P99.9 各进程却横跨 0.152–8.290，一轮从 331 ns 恶化到 2,744 ns。系统暂停的成因没有独立归因。16 B × 1 的 P99.9 配对中位为 1.063，每臂每进程 131,072 个样本，保留为较小样本格。单看最快时间或合并样本会掩盖反例。

每个进程、每种长度均对 8,192 个命中/缺失查询核对完整 u64 摘要及实际值。附加控制覆盖过期、覆盖与跨实例数据、增长、删除，以及故意给出相同 Hash 流的非 Clone 后缀键和非 Clone 值。32 个不同常驻键、64 个查询逐次核对基线与新路径真实 Eq 的调用顺序。该设计避免要求调用者把原生对象序列化。给任意黑盒借用对象自动拆前缀会改变约定；具有内部可变性或可观察副作用的用户自定义 Hash 也不在显式稳定字节前缀的等价证明内。这里测的是有分组信息的读者，成本不含从无序请求里发现前缀、重排网络操作或维护一个全局前缀字典。

### 已有整键接口何时胜出

主实验的 16 个前缀、每个 512 个可查询后缀可以预先枚举，即使某些组合当前缺失也能准备句柄。这给了现有 `PreparedRead` 一个比前缀法更强且合理的对照。独立补证固定在 256 B × 8，按已知组号与后缀编号直接索引 8,192 个完整句柄，同样通过表去检查最新值和 TTL。六进程，每进程八个平衡配对。另测每 262,144 查询重建、销毁整个目录的窗口，避免免费摊销准备费用。

| 整键目录的成本口径 | 整键/前缀吞吐 | 整键/前缀 CPU/op |
|---|---:|---:|
| 只计建好后的使用 | 1.993× | 0.502× |
| 计全部 8,192 个查询、句柄的构建及销毁 | 1.709× | 0.585× |

重建窗口中前缀法与整键法各用 32.52、19.04 线程 CPU ns/op。8,192 个稳定查询及 8,192 个句柄的两个向量共请求 384 KiB 载荷，另有两个向量头共 48 B；前缀句柄类型为 96 B，每批一个。这些数字未计进程 RSS。整键目录能以简单算术定位，是这个负载给出的有利条件；若必须为用户临时提交的任意键另建索引，应重新计入定位和状态维护。可枚举且反复出现的完整键，应保留现有整键入口的优先地位。不能把前缀法相对普通读的 2.789 倍当作相对整键句柄的成绩。

### 到达时才出现的后缀

另一项补证去掉了可预建的稠密缺失键目录。仍为 256 B × 8，半数查询命中原有 4,096 项；另半数的后缀由不重复计数经双射映为稀疏值，每一个缺失后缀在逻辑流中首次到达。普通读和前缀读重放同一条序列，每个新配对使用不重叠的缺失区间，无需从无序请求搜索或重排前缀。计入在线输入生成及前缀句柄构造，四进程各八个平衡配对、每臂 262,144 查询。相对普通读，前缀法吞吐为 **2.753 倍**（2.707–2.784），线程 CPU/op 为 **0.363 倍**（0.359–0.369），两臂 CPU 中位分别为 91.05 和 32.91 ns/op。这是单条件补证，未采集逐笔尾延迟，仍未测生产流量或通用整键缓存。与稠密反例合看，决定是否值得为前缀提供能力的是调用者在查询前已经知道什么，以及为利用这些信息需要常驻多少状态。

## 新实验二：只存表内重定位实际消费的位

固定 `hashbrown 0.17.2` 的初始桶为 `(h as usize) & (B−1)`，组间探测按三角序列推进；H2 只用七位。保持起始桶、标签、相等比较、操作顺序和初始表相同时，非结构性查找、重建、原地重排的探测可以对步骤归纳。相同的完整哈希分片选择仍在表外完成。要求复现的是布局和控制字节行为，用户键域可以任意，碰撞仍查 Eq。[探测与同组判定](https://github.com/rust-lang/hashbrown/blob/838464314d0fac9e797c9dc1da99e5a4c07c54ae/src/raw.rs#L2455-L2479) · [表 API 对哈希一致性的要求](https://github.com/rust-lang/hashbrown/blob/838464314d0fac9e797c9dc1da99e5a4c07c54ae/src/table.rs#L676-L705)

- 64 位：保留低 25 位及最高 7 位，紧凑编码为 `u32`；用于表 API 时将这 32 位放回原位置，其余置零，记作 P(h)。当 B≤2²⁵ 时，对任意 h，P(h) 和 h 具有相同初始桶和标签。不用猜测业务键，不重新执行任何驻留键的 Hash。
- 64 位边界：当 B=2²⁶，任取仅在第 25 位不同的一对摘要，二者的基线首桶不同，P(h) 却相同。此处只需一个位反例，不必构造巨大实表。若所有表入口一致使用 P(h)，完整 Eq 依旧可维持字典正确性，但基线的初始桶分布和抗集中保证已经不能逐位继承；也无法仅由此前存下的 32 位在未来扩容时找回该位。用额外存储、重新执行用户 Hash 或改变表结构来跨过阈值，均有额外的生命周期或语义成本。
- 32 位：h1 和 H2 仅用低 32 位；全 64 位仍可用于分片。记录已在所属分片里，直接缓存低 32 位，能覆盖该目标所有可表示且可分配的表容量。此项是针对冻结依赖的源码推导。本轮 ELF 均为 x86-64；32 位上的布局、CPU 和部署验证尚缺。
- 更一般地，若已知所属分片，分片位无需在每条记录中重复保存；是否省下真实字节取决于编码、对齐和传递分片身份的成本。控制字节本身也含 H2。一部分信息可从布局取得，并不等于现有公开回调能够零成本取得它。

**依赖接口曾暴露一个实际错误。** 首版在插入和普通查找传入 h，给重建回调返回 P(h)。尽管被测场景的桶位相同，这不满足 `HashTable` 要求回调返回初次插入时同一哈希值的公开合同。已修正为所有表入口统一使用 P(h)，包括查找、TTL 原地更新、新插入、增长、缩容、批次预留和回滚；分片和批次全哈希查重仍用 h。最终数字取自修正后重新生成的 ELF。首版脚本、ELF 和输出保留在 `address/first-instrument/`，供复核为何仅比较最终值或位置并不足够。[增长与缩容合同](https://github.com/rust-lang/hashbrown/blob/838464314d0fac9e797c9dc1da99e5a4c07c54ae/src/table.rs#L757-L845)

**实测。** 相同工具链分别编译基线加观测用例、修正后的有限域候选。为复现两个 ELF 的逐键桶位，结构对照用固定的 `BuildHasherDefault<DefaultHasher>`，不拿这个固定种子作安全或性能测量。受保护的生产构造器没有改为固定种子。1 和 256 分片分别经历增长、缩容、批次再增长和真实已摘除记录的错误回滚。按三个阶段逐一复核全部存活键、分片、桶索引及返回值，两个 arm 的六份逐键清单完全一致。每个 ELF 的默认 feature 库测试 13 项通过，包括此次新增的一项；另在两个最终副本各自执行默认 Memory 的库与集成测试，各 62 项通过（包含库内用例），原始清单可直接比较。代数脚本另外对 32/64 位目标的每个桶宽验证零向量和 64 个单位向量；这里的函数都是选位与复制，因此基向量检验配合坐标证明覆盖全部 h，并未把随机样本当作证明。

| 原生 K, V | 实测记录宽度，原 → 投影 | 单表请求字节，原 → 投影 | 变化 |
|---|---:|---:|---:|
| `u32, u64` | 40 → 32 B | 335,888 → 270,352 | −65,536 B（−19.51%） |
| `[u8;16], u32` | 48 → 40 B | 401,424 → 335,888 | −65,536 B（−16.33%） |
| `u64, u64` | 40 → 40 B | 335,888 → 335,888 | 0 |
| `u32, u32` | 32 → 32 B | 270,352 → 270,352 | 0 |
| `String, Vec<u8>` | 72 → 72 B | 598,032 → 598,032 | 0 |

各格均为 7,000 个常驻条目、8,192 桶；数字来自实际 `size_of::<Record<K,V>>()` 和 `HashTable::allocation_size()`。字段少 4 B 在两种布局使 stride 少 8 B，在另外三种完全被对齐吸收。该计数不含外部 String/Vec 载荷、分配器舍入或进程 RSS。本实验不以表字节数推断读写速度；只要越过单片容量上限，当前 64 位候选就应失去逐位分布等价的资格。因此它没有获得通用生产采用资格。

## 采用边界

| 使用条件 | 现有证据支持的选择 | 证据尚未覆盖的部分 |
|---|---|---|
| 任意原生 K，首次出现或变化的查询，不可信输入可达 | 现有实例随机化哈希、一次求值、分配不同的路由/桶/标签位、完整 Eq | 任意其他安全哈希在全部平台和完整操作集合上的优势 |
| 完整查询稳定、已持有句柄或可低成本直接索引 | 现有 `PreparedRead`。同机的稠密目录即使计入本轮重建成本仍占优 | 大目录的总内存、并发冷读，以及无法直接索引时为找到句柄支付的成本 |
| 一组到达的不同查询原生共享长且稳定的前缀 | 同一 Sip 状态的显式前缀复用已有特定读路径收益 | 实际前缀长度和连续复用频率、冷大表、多调用者、混合更新、跨架构和稳定尾部 |
| 只想减少 resident hash 的空间 | 依目标字长和表容量取舍，先以真实 K/V 的记录宽度验算 | 任意容量 64 位升级方案的完整成本、32 位实测、实际 RSS 与读写延迟 |

这项研究没有产出需要默认更换的新散列原语。其工程价值在于明确了什么时候可以精确地少混合、少保存，以及什么时候已有接口能用更少的 CPU 完成同样的读取。对于不具备稳定前缀、稠密身份或许可容量界的通用工作负载，本轮数据支持保留冻结基线。

## 附录 A　既有研究与本轮复算

基线为 `1be418ac11b1df90e8291968b74f0a56ea16e70f`。下表的日期和提交均随原研究，历史吞吐和 CPU 比不能回填为该基线的本轮实测。恢复来源包括冻结提交中的收敛档案、研究分支的报告和原始逐轮文件、公开 issue 的结果与勘误。部分早期完整 ELF/HDR 未公开，本轮保留其能追溯至原汇总和公开原始材料的结论。正式证据与参考清单如下。[冻结核心审计](https://github.com/nazozero/nazo-state/blob/1be418ac11b1df90e8291968b74f0a56ea16e70f/docs/convergence/CORE_AUDIT.md) · [安全合同](https://github.com/nazozero/nazo-state/blob/1be418ac11b1df90e8291968b74f0a56ea16e70f/docs/convergence/SECURITY_REVIEW.md)

### 表示和寻址的数学先例

| 固定研究 | 已建立的结果 | 对当前问题的约束 |
|---|---|---|
| #3 `5fc11dd7`，#8，#14 | 精确字典、quotient、分组 page、配对 word 与 bitmap/rank 已有先例。8,388,608 键，word-paired 的依赖命中为 202.505 ns，hashbrown 为 295.883 ns。独立命中分别为 47.518 和 35.262 ns，排序翻转。等终态换入换出后，rank 表容量从 29,676,320 B 升到 37,532,704 B。 | 键空间限制、依赖链、页内来源、搬移及增长历史都需保留。静态节省不能直接转为通用动态字典收益。[#3](https://github.com/nazozero/nazo-state/issues/3) · [#8](https://github.com/nazozero/nazo-state/issues/8) · [#14](https://github.com/nazozero/nazo-state/issues/14) |
| #8，#16，#26 `9ab062fb` | 局部四槽来源解码，三种残值和一次移动有 K4 正构造。后续建立了包括重复残值和原生值的有限 79 状态族、证明特定乘积族成立。数值四槽四残值零额外位、一次存活记录移动的全模型仍悬而未决。 | 物理排列能携带信息。模型上的搜索超时和一类构造的成功，都不能推出任意键、任意 `Hash`、可并发动态表的寻址下界。[#16](https://github.com/nazozero/nazo-state/issues/16) · [#26](https://github.com/nazozero/nazo-state/issues/26) |
| #18 `ab9326a9`，#21 `e4743a07` | 多项式/代数定位内核 C1/C2 各 0/128 严格阶段优势、0/16 一致生命周期优势。固定线性模型满足全部排列且最小仿射秩时，两探测限制逼出环及最坏线性换位修复；三探测树以 n−1 个符号支持对数修复。 | 计入任意原生键到行的定位、缺席认证、搬移和非 Clone 所有权。该推导不能给 SipHash 的轮数、CPU 时钟或通用字典探测数确定下界。[#18](https://github.com/nazozero/nazo-state/issues/18) · [#21](https://github.com/nazozero/nazo-state/issues/21) |
| #19，#22–25，#27–29，#32，#40 | 固定二元权二列与拒读集合的最优解可归约为至多两次普通最小割。残差的秩刻画该线性模型的必要表示；稀疏读取、发现或坐标转换另收费。#28 精确身份提升给出幸存记录最少跨块搬移；任意键的 finder 仍需支付。#32 的小布局编译优化从 4 条记录的约 1359.9→298.7 ns，到了 16,384 条记录变为 201643→203727 ns。 | 支持域、查询依赖和原生身份互相制约。固定索引的局部证明、可付费的冗余、可发现并原子发布的动态引擎，各自的结论要守住模型边界。[#19](https://github.com/nazozero/nazo-state/issues/19) · [#24](https://github.com/nazozero/nazo-state/issues/24) · [#25](https://github.com/nazozero/nazo-state/issues/25) · [#27](https://github.com/nazozero/nazo-state/issues/27) · [#28](https://github.com/nazozero/nazo-state/issues/28) · [#32](https://github.com/nazozero/nazo-state/issues/32) · [#40](https://github.com/nazozero/nazo-state/issues/40) |
| #33，#34，#37，早期 #42 | 收敛到按需借用、原生内联记录、成熟的分组 Swiss 表、缺席才引发结构变化。非 Clone 值在通常借用合同下可移动，无须给每条记录稳定永久地址。指针/arena、直接槽、有代号的提示、位置提示、预热和初次定位都已有对照。颜色路由在自然增长的 393,204 次重建路由中只有 180 次处于可删除访问窗口；512 个全碰撞键令原始 slab 保留约 16 倍。 | 新方案须计入构造、命中/缺失、取代、删除、再增长、过期扫描、原生析构和比较。稳定句柄仅在调用者已直接拥有稳定身份时省去查找；不能免费引入全局定位表。[#34](https://github.com/nazozero/nazo-state/issues/34) · [#37](https://github.com/nazozero/nazo-state/issues/37) · [F6 完整报告](https://github.com/nazozero/nazo-state/blob/564a15be867ba8c7c8d2f621bf1d637641317dce/research/issue42-paid-location/REPORT.zh_CN.md) |

### 直接影响哈希与寻址决策的工程证据

| 研究和对象 | 能复用的结果 | 保留的反例或限制 |
|---|---|---|
| Q7 `934fb464`、Q8 `f6984cd0` | 同布局缓存完整 resident hash，在所测生命周期省掉 26,108 次重算。固定种子 FoldHash 0.2.0 的 65,536 条自然构建对照中，缓存/重算的每插入时间比，u64、256 B、1024 B 键分别为 0.9091、0.5499、0.4565。对 256 B 键少输入 6,892,512 个 `Hasher` 接口字节；相应实验布局下 131,072 桶的 8 B stride 差价为 1 MiB。满表已有键替换，lazy 保持 56，entry 路径容量变为 112。 | 接口字节不能计作总线字节。完整 hash 六谓词减少负查询 `Eq`，256/1,024 B miss 的 CPU 比为 0.9323/0.9150，但 u64 mixed50、256 B tx2 和更高容量压力 tx2 为 1.0997/1.1357/1.2912；u64 mixed50 P99.9 四轮皆退。Q8 显式缩容省表分配 93.75%–94.99%，再增长七种条件 CPU 比都大于 1。该轮原计划仅 253/342，未取得正式分配 census。[Q7](https://github.com/nazozero/nazo-state/blob/934fb464bcb800d6c4445d6ec83d191ff4fdcc5e/research/minimum-storage-round7/REPORT.zh_CN.md) · [Q8](https://github.com/nazozero/nazo-state/blob/f6984cd08bf5387dfc841ed2261ed03a1794c4e6/research/capacity-round8/REPORT.zh_CN.md) |
| F10 `713fd8f` 的既有测量和 F10 独立路线 | Kevy Embedded 7.0.0 的分片与内表同时消费同一个确定性哈希的低位。256 分片，65,536 命中和 65,536 缺席，真实平均 16 槽探测组分别由 4.637558/8.741592 减到 1.002029/1.022385（私有中位路由）。实际 `(shard, home)` 组合数从 504 变 51,341，总桶只从 129,024 变 129,280。 | 反向令 Nazo 使用低位的单线程对照也退化。单片本应同路的对照仍有计时差，故只能定位额外探测，不能将耗时全部归给路由，更不能认定 cache miss 份额。F10 Exact/官方 Kevy 读吞吐的名次随无逐次/抽样/全量计时变化。Exact 专一键型与私有竞品不取得默认安全合同资格。[主收据](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7267891134) · [反向控制](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7268269354) · [冻结表](https://github.com/nazozero/nazo-state/blob/1be418ac11b1df90e8291968b74f0a56ea16e70f/docs/convergence/evidence/f10-paired-tables.md) |
| F11 `58b49861` 的历史本地测量与冻结汇总 | 保留同一算法、随机盐与输入语义，强制内联一处 SipHash-1-3 write 后，固定 16 B 路径的主 ELF 72 B 中间状态、两个调用消失；局部 short/stream hash CPU 比 0.9050（三对）。 | 完整读相对 std 吞吐 0.928936、CPU/op 1.086395，4/5 不利；改值写吞吐 1.101626、CPU 0.910152，5/5 有利。另一个组件 ELF 并未消掉相同调用。跨 ELF 拼接和用指令数折算纳秒均无依据。[F11 收据](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7270300593) · [冻结配对表](https://github.com/nazozero/nazo-state/blob/1be418ac11b1df90e8291968b74f0a56ea16e70f/docs/convergence/evidence/f11-paired-tables.md) |
| #62，#64，F `abcd8745` | 官方对照下标准安全读在 #62 六对的吞吐/CPU 比为 0.980506/1.009889。#64 的 64/256/1,024 分片四调用者读吞吐比为 0.752033/0.976776/0.904329。65,536 键下 16 B prepared 复用八次、计构造和销毁，Vec/slice 的 CPU 比为 0.849016/0.755129。 | #62 同 PID 固定工作量 CPU 比 1.166719，保留为独立估计。#64 64 分片的相对差距主要来自参考端变快；Nazo 自身三格为 46.322/46.727/45.814 M/s。64 B Vec 只用一次的完整 prepared CPU 比 1.089551。句柄元素尺寸 24/32 B，另有稳定键。常量 hasher 对 32 个不等键全碰撞，缺失需 32 次完整 `Eq`，仍正确返回。原 #62 包没有全部 ELF、HDR 和回执。[#62 复算](https://github.com/nazozero/nazo-state/blob/1be418ac11b1df90e8291968b74f0a56ea16e70f/docs/convergence/evidence/CNB62_REASSESSMENT.zh_CN.md) · [#64 衍生报告](https://github.com/nazozero/nazo-state/blob/abcd8745e4a85657dd22e41cf4be7d383bcefec2/research/read-convergence-after64/REPORT.zh_CN.md) |
| #33 `6c154ff2`，#70 | 固定同键集、同请求和分片占用数，去掉独立写者之间的分片冲突，完整吞吐 28.44→102.53 M/s，CPU 126.29→31.12 ns，P99.9 2504→81 ns。#70 双键直接映射对基线的独立复验幅度收缩至吞吐 1.037、CPU 0.962。 | 若调用者共享全部键，去争用对照只剩 1.246 倍吞吐，中位数掩盖两对退化。分片放置、锁等待、缓存行迁移不能由哈希组件计时分摊。特定双键静态路由也不能推广全部动态批次。[#33 双表配对](https://github.com/nazozero/nazo-state/blob/6c154ff275eb61f4565e7fc0dcac5618cbddcfaa/research/33-shared-update/RESULTS.md) · [#70](https://github.com/nazozero/nazo-state/issues/70) |
| #86 `1756e09d`，预筛、密钥算法与哈希状态 | AES 硬件后端上，标准 AES-128-CMAC（128 位实例密钥，截左 64 位）接入完整 native API，四种无逐次计时负载 CPU 增至 1.969–2.868 倍。输入与 `Eq` 保留。已有同表全哈希预筛、显式 build/finish、prepared、固定长度前缀 Hasher 状态缓存均已实测。 | 8K/4 预筛 CPU 比 0.966、P99.9 比 1.154。缓存一次流长度的状态在 65K/4 命中吞吐 1.047、CPU 0.927、P99.9 1.014；8K/4 命中及 4 KiB 写 P99.9 为 1.111/1.135。负例只约束被测实现，不能推论所有 AES、所有 SipHash 兼容特化均不可能改进。[原始读路径报告](https://github.com/nazozero/nazo-state/blob/1756e09d/research/native-read-path/README.md) · [长度状态实验](https://github.com/nazozero/nazo-state/blob/1756e09d/research/engine-kevy/hash-prefix/README.md) |
| #86 `1756e09d`，真实 Kevy 路径 | `KevyHash for [u8]` 走 `hash_bytes_pipelined`；旧的 Rust `std::hash::Hasher` 适配 `FxHasher` 是另一条算法。16,384 次多片公开 `get_with` 实际触发 32,768 次 byte hash；单片 16,384 次。原库、保留原算法的分流、随机替换、Nazo 四臂分列。 | 把路由与内表两处换成 Rust `RandomState::hash_one`，65K 命中相对同 ELF 分流对照 CPU 1.362 倍、吞吐 0.715 倍。密钥访问、键位置、探测和两次散列同时变化。原官方与私有构建也有差异。普通 65K/4 命中，历史 Intel/EPYC 吞吐 Nazo/官方 0.796/1.023，缺失 1.231/1.407；均为 x86-64。工程候选 `72ea102a` 的这组成绩不能改标为本轮 `1be418ac` 成绩。[勘误](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7260550220) · [真实插桩与四臂](https://github.com/nazozero/nazo-state/blob/1756e09d/research/native-sync/kevy-hash-cause/README.md) · [两站完整面板](https://github.com/nazozero/nazo-state/blob/1756e09d/research/engine-kevy/DECISION.md) |

### 本轮从历史原始行重新计算

三份数据均出自 `1756e09d`。先校验 Git blob，再依同一独立轮和工作量计算比例后取中位。`CMAC` 的吞吐由每组 `ops/wall_ns` 得到，CPU/op 来自 `process_ns/ops`。Kevy 的主比较用相同执行文件内的 `random` 和 `dispatch` 两臂，两组 `ops`、请求 seed 和成功逐键 oracle 已核对，均未混入单片或计数干预。随附脚本可在 Python 标准库执行。

| 原生已发表实验 | 对数 | 吞吐比 | CPU/op 比 | CPU 有利轮数 |
|---|---:|---:|---:|---:|
| CMAC/标准，65K 命中，单调用者 | 6 | 0.507705 | 1.969400 | 0 |
| CMAC/标准，65K 命中，四调用者 | 6 | 0.469947 | 2.149316 | 0 |
| CMAC/标准，65K 缺失，四调用者 | 6 | 0.350771 | 2.868217 | 0 |
| CMAC/标准，65K 库热集 64 键，四调用者 | 6 | 0.386619 | 2.617334 | 0 |
| Kevy 随机/原分流，65K 命中 | 3 | 0.714685 | 1.362472 | 0 |
| Kevy 随机/原分流，8K 命中 | 3 | 0.698748 | 1.449098 | 0 |
| Kevy 随机/原分流，65K 缺失 | 3 | 0.801214 | 1.275259 | 0 |
| Kevy 随机/原分流，65K 80/20 | 3 | 0.833774 | 1.212045 | 0 |

`(candidates−finds)/domain` 还原六个独立盐下每千个查询的额外完整比较次数。65K 库热集 64 命中为 0，65K 全域命中 4.005432，65K 缺失为 62.583923。冷键、截止位置、冲突键、同一记录的必需相等比较没有被平均标签概率替代。新复算不增加独立物理测量轮数。[原 CMAC 96 阶段](https://github.com/nazozero/nazo-state/blob/1756e09d/research/native-read-path/cmac/runs.jsonl) · [原干预 84 进程](https://github.com/nazozero/nazo-state/blob/1756e09d/research/native-sync/kevy-hash-cause/rounds.jsonl) · [原标签 30 行](https://github.com/nazozero/nazo-state/blob/1756e09d/research/native-read-path/evidence/predicates.csv)

### 恢复范围

本轮按冻结核心档案、相关 issue/评论和历史分支报告检索 resident hash、cached hash、partial hash、compact hash、32-bit / 32 位、hash32、截断、压缩和指纹。Q7 的同布局重算、保留全部 64 位与删除缓存的控制，已有的整表查询过滤，以及 #3 的有限页来源/余数编码，各自回答了不同问题。在上述可见记录中未找到专门对 hashbrown 0.17.2 的重定位输入，证明哪些位可在整个增长、缩容生命周期中省去，并以等价物理布局验证的既有研究。该判断限定于取到的公开资料。查询时仓库的 #93 是同基线完整引擎竞争基线项目，尚无公开评论、实验结果或专门安全哈希候选。本轮没有把它的计划列为结果。[#93](https://github.com/nazozero/nazo-state/issues/93)

## Redis、Valkey 的实际主键路径

| 固定产品 | 源码可核查的主键哈希与索引 | 对比边界 |
|---|---|---|
| Redis 8.12.0，`215f2e33` | 主键字典的 `dbDictType` 指向 `dictSdsHash`，以 SDS 的实际长度送入 `dictGenHashFunction` 并使用启动种子。字节块压缩 1 轮、最终化 2 轮，即 SipHash-1-2。 | 主键以字节串表示；具体轮数、输入边界与 Rust 泛型 `Hash` 不同。[主键字典](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/server.c#L632-L648) · [字节哈希](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/dict.c#L103-L120) · [实际轮数](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/siphash.c#L127-L178) |
| Valkey 9.2.1，`d1a55172` | `kvstoreKeysHashtableType` 指向 `sdsHashConfigurableSeed`，调用 SipHash-1-2。默认使用随机生成的种子，也允许显式配置以维持顺序。哈希表以低位选桶、最高 8 位作二次筛选。 | 固定种子与默认随机部署应分列；协议、命令调度及数据表示不能从散列源码推得完整性能。[主键表](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/server.c#L703-L715) · [种子](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/server.c#L8134-L8142) · [轮数](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/siphash.c#L126-L177) · [标签](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/hashtable.c#L436-L439) |

## 附录 B　上游实现与信任合同

### Kevy 7.0.0 的两种键散列

Nazo 验收清单固定 `kevy-embedded 7.0.0`，包 SHA-256 为 `577732ec11ada98a0ddb3c6d2d27e1cb7b9fb40e5a9648a16a4587ced58fc5a4`，关闭默认 features，开启 `core,persist`，记录上游提交 `e756b61f68c90f889757914eed4ebe608e1ea0dd`。上游带注解的 `v7.0.0` 标签指向 `c9ab549dad6970f1ab4816b97e5ef306cb5aef16`。本次分别取两端的五份源文件逐字比较，`kevy-hash/src/lib.rs`、`kevy-embedded/src/shard.rs`、`kevy-map/src/map_keyed.rs`、`kevy-store/src/keyspace_map.rs`、`kevy-bytes/src/lib.rs` 均一致。哈希实现文件的 Git blob 为 `4846a4b438b9bcd2cd41c099226b96c9de4b79f5`。身份核对范围是这五个文件，包 SHA 是项目验收清单登记值。[验收清单](https://github.com/nazozero/nazo-state/blob/1be418ac11b1df90e8291968b74f0a56ea16e70f/acceptance/versions.json) · [标签解引用](https://api.github.com/repos/goliajp/kevy/git/tags/a53f29867e7adffa65638c5c6dec68d8f1ff581c)

| 入口 | 真实工作 | 工程含义 |
|---|---|---|
| `FxBuildHasher` / `FxHasher` 通用 Rust 入口 | 一次 `write` 先吸收 8 B 字，再处理 4 B 与逐字节尾部。状态更新为 rotate-left 5、异或、乘固定奇数。最后三次 xor-shift、两次乘法作 MurmurHash3 的 `fmix64`。初值固定。 | 连续两次 `write` 与合并成一次 `write` 可产生不同结果，这是合法的 Hasher 行为。源码保留了小输入语料在部分类型/编码下的结构性碰撞记录；不能移植这些记录到专用字节热路径。[源码](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-hash/src/lib.rs#L204-L316) |
| `KevyHash for [u8]` / `Vec<u8>` | `hash_bytes_pipelined` 取 rustc-hash 2.x 风格的两个状态。≤16 B 时首尾覆盖全部字节，分 0、1–3、4–7、8–16 B 四种情况。长键每 16 B 更新一个状态，交替两条依赖链，并处理可能重叠的末 16 B。宽乘积高低半部异或，注入长度，再作 `fmix64`。 | Embedded 的字节路由和 keyspace 非空表查找走这个入口。其输出来自公开常数，没有实例秘密。自研的部分包括路径选择、开销和表的配合；混合原语直接借用了已有设计。[字节算法](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-hash/src/lib.rs#L118-L200) · [trait 绑定](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-hash/src/lib.rs#L398-L435) |
| `KevyHash for u64/u32/i32` | 从零状态直接采用整数混合和 `fmix64`。 | 专用 trait 对整数和字节有不同算法；泛型 Nazo 不能要求每种现有 `K: Hash + Eq` 额外实现该 trait。[整数实现](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-hash/src/lib.rs#L429-L458) |

单分片 Embedded 跳过路由哈希。多分片时 `shard_idx` 先对字节键哈希，以低位掩码或取模选分片；持锁后 keyspace 的 `KevyMap<SmallBytes,Entry>` 借用查询，在非空表的 `find_by_borrow` 又调用 `kevy_hash`，用低位选首位置及高七位筛选候选，随后比较键。这是源码上的两次求值位置；编译器是否公共子表达式消除要看特定 ELF。Kevy 将安全假设明确限定为单信任域。能选业务键的外部用户是否与服务属于单信任域，需要单独确定，单线程和分片本身不能赋予此保证。[路由](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/shard.rs#L35-L45) · [表类型](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/keyspace_map.rs#L18-L32) · [查询](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-map/src/map_keyed.rs#L307-L338) · [安全边界](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-hash/src/lib.rs#L13-L20)

### 七个成熟算法族

表中的速度机制由冻结源码导出；安全栏区分标准库实际配置、算法作者自述和本轮审计能够确认的边界。各算法没有在相同机器、冻结引擎、等价安全合同下得到一张可直接排序的成绩表。

| 算法与版本 | 数学机制与实际类型入口 | 物理成本与安全边界 |
|---|---|---|
| SipHash，Rust 1.100.0 | 四个 64 位状态字，以加、循环移位、异或实施 ARX 轮。每 8 B 吸收一个字，尾部及长度也占一块。标准库 `RandomState::build_hasher` 注入两个 64 位密钥给 SipHash-1-3；`DefaultHasher::new()` 在该版本采用两个零密钥，不能代替生产对照。 | 标量整数指令，跨主流目标可用；同一消息有轮间依赖，不同消息可并行。Rust 每线程缓存随机起始密钥，建新 `RandomState` 时递增其中一个字，并非每次哈希读取系统随机源。作者论文给出的是带密钥短消息 PRF 设计，经典 2-4 与本地 1-3 必须分开归责。本轮沿用冻结基线提供的 HashDoS 防护证据强度。[Rust 随机状态](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/library/std/src/hash/random.rs#L41-L107) · [分组与轮](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/library/core/src/hash/sip.rs#L256-L383) · [论文](https://www.aumasson.jp/siphash/siphash.pdf) |
| FxHash，rustc-hash 2.1.3 | 当前版整数累加使用模字长多项式 `h ← (h+x)·K`，结束时旋转 26 位（64 位目标）或 15 位（32 位目标）。字节 `write` 先压缩为单一 u64 再注入。 | 整数指令少，长字节采用并行宽乘混合，窄字目标可选不同实现。默认零初值与确定性设计面向编译器。可设 seed 只改变初态，不能用作与 Sip13 等级相同的证据。亦不可将 2.x 整数递推写成早期 Fx 的 rotate-xor-multiply。[实现](https://github.com/rust-lang/rustc-hash/blob/c13e7ccca705e6255387a2ebc6dca142d6881621/src/lib.rs#L59-L193) · [字节](https://github.com/rust-lang/rustc-hash/blob/c13e7ccca705e6255387a2ebc6dca142d6881621/src/lib.rs#L197-L312) · [作者定位](https://github.com/rust-lang/rustc-hash/blob/c13e7ccca705e6255387a2ebc6dca142d6881621/README.md) |
| aHash 0.8.12 | AES 路径更新 AES 状态与 shuffle-add 累加状态，大块使用多条更新链；fallback 对整数做乘积混合，对块用秘密字、折叠乘法和旋转。支持标准 Rust Hasher 各整数写入。 | 这版在 x86/x86-64 依赖编译期 AES feature，在 ARM/AArch64 还检查该 crate 的 `nightly-arm-aes`；同品牌 CPU、不同构建可能走不同算法。上游主张未知密钥下的哈希表抗 DoS；作者明确说明缺少其所要求的密码学同行评审。此处判定是等价证据不足，未判定已被攻破。[后端选择](https://github.com/tkaitchuck/aHash/blob/10c4f487e85c62bb12618ab5a4bb84b16802cdad/src/lib.rs#L105-L118) · [AES](https://github.com/tkaitchuck/aHash/blob/10c4f487e85c62bb12618ab5a4bb84b16802cdad/src/aes_hash.rs#L82-L101) · [fallback](https://github.com/tkaitchuck/aHash/blob/10c4f487e85c62bb12618ab5a4bb84b16802cdad/src/fallback_hash.rs#L92-L120) · [FAQ](https://github.com/tkaitchuck/aHash/blob/10c4f487e85c62bb12618ab5a4bb84b16802cdad/FAQ.md) |
| FoldHash 0.2.0 | 短串使用首尾覆盖读、秘密状态与折叠乘，长串多路并行；短整数连续写入可缓存在 128 位状态中。quality 的 finish 在 fast 结果上增加一次折叠乘。 | 宽乘表达式在部分平台改用窄乘组合；随机状态主要取地址随机化，可补入时钟等熵。作者只主张最低限度 HashDoS 防护，并列出持续观察状态的攻击者为不适用情形。统计质量的 quality 变体不升级此信任合同。[字节与目标分支](https://github.com/orlp/foldhash/blob/40424f4c27d78e8bff27d3a85da2ae9f71c328ad/src/lib.rs#L143-L347) · [整数累积](https://github.com/orlp/foldhash/blob/40424f4c27d78e8bff27d3a85da2ae9f71c328ad/src/fast.rs#L34-L122) · [种子](https://github.com/orlp/foldhash/blob/40424f4c27d78e8bff27d3a85da2ae9f71c328ad/src/seed.rs#L133-L176) · [边界](https://github.com/orlp/foldhash/blob/40424f4c27d78e8bff27d3a85da2ae9f71c328ad/README.md) |
| RapidHash，C V3 与 Rust 4.5.1 | C 的 `rapid_mum/rapid_mix` 将宽乘的两半混合，短/长键分流，V3 长块可七路累加。Rust 版须分开指定可移植 V3 字节 API、fast/quality 原生 Hasher。后者支持连续整数写入缓冲，不要求跨版本和目标产出相同位串。 | 通用标量可移植；长载荷有指令并行度，短键须付末端混合。Rust 的 `RandomState` 可随机化秘密，种子来源及保证依赖 features 和目标；C 默认公开常数组属于不同配置。作者把防护限定在不知道秘密的非交互式对手，并披露长期交互观测边界。[C V3](https://github.com/Nicoshev/rapidhash/blob/1ae7842f59f25929a338e5a76e3fa350673e48e1/rapidhash.h#L208-L343) · [Rust 整数/字节](https://github.com/hoxxep/rapidhash/blob/7eb34028b77ea945c005c5e089068e31de14939b/rapidhash/src/inner/rapid_hasher.rs) · [作者安全合同](https://github.com/hoxxep/rapidhash/blob/7eb34028b77ea945c005c5e089068e31de14939b/rapidhash/README.md#L260-L290) |
| GxHash 3.5.0 | 128 位 SIMD 向量，分块压缩，随后 AES 加入种子并终结。原生整数和字节路径均有专门实现。 | 该版在 x86 需要 AES + SSE2，ARM 路径需要 AES + NEON，缺失时编译失败。上游还披露短块读取使用对 Rust 安全边界有争议的优化。随机化提供基本防御，上游没有给出与基线相同的安全资格。仅在特定机器与配置的快速数据不能支持通用默认。[核心](https://github.com/ogxd/gxhash/blob/6438a7bc2a78d9426bea7671a044f82d3f767dc2/src/gxhash/mod.rs#L66-L151) · [x86](https://github.com/ogxd/gxhash/blob/6438a7bc2a78d9426bea7671a044f82d3f767dc2/src/gxhash/platform/x86.rs#L1-L50) · [ARM](https://github.com/ogxd/gxhash/blob/6438a7bc2a78d9426bea7671a044f82d3f767dc2/src/gxhash/platform/arm.rs#L1-L48) · [声明](https://github.com/ogxd/gxhash/blob/6438a7bc2a78d9426bea7671a044f82d3f767dc2/README.md#L28-L58) |
| XXH3，xxHash 0.8.3 | 64 位输出的 0–16 B 有多个专门分支；17–240 B 混合多个 16 B 片段；超过 240 B 采用 64 B stripe、8 个累加器，按块扰动及最后归并。 | 长输入可用 SIMD，保留标量后端。C 接口接收字节和长度；Rust 通用复合键还需保持字段边界及 Hash 约定，不能按对象内存布局直接喂给 C。可带 seed 或 secret；官方规范没有承诺抵御有意碰撞，公开的跨版本稳定输出也不是引擎的必要合同。[规范](https://github.com/Cyan4973/xxHash/blob/e626a72bc2321cd320e953a0ccf1584cad60f363/doc/xxhash_spec.md) · [宽乘短路径](https://github.com/Cyan4973/xxHash/blob/e626a72bc2321cd320e953a0ccf1584cad60f363/xxhash.h#L4565-L4700) · [中长度实现](https://github.com/Cyan4973/xxHash/blob/e626a72bc2321cd320e953a0ccf1584cad60f363/xxhash.h#L4766-L4825) |

### 可复算的源级成本

在 Rust 1.100.0 的 SipHash-1-3 中，给定真实进入 hasher 的连续消息长 `n` 字节，逻辑 SipRound 次数为 `floor(n/8) + 4`。在 64 位目标上，`Hash for [u8]` 先写一个 `usize` 长度，故 `L` 字节业务键对应 `n = L + 8`。整数 `u64` 单独写为 8 B，字符串则由该 Sip 实现加 1 B 的结束标记。这也说明简单把字节微基准套在不同原生类型上会既错计输入、又错计边界。[切片与整数](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/library/core/src/hash/mod.rs#L806-L836) · [切片长度](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/library/core/src/hash/mod.rs#L930-L940) · [字符串与终结](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/library/core/src/hash/sip.rs#L300-L324)

对 Kevy 7.0.0 的一次 `KevyHash for [u8]`，`L ≤ 16` 时源码含一次 64×64→128 折叠乘；`L > 16` 时为 `1 + floor((L−1)/16)`。两种情况最后均有 `fmix64` 的两次低 64 位乘及三次 xor-shift。8、16、64、256 B 的单次键散列中，Kevy 宽乘数量分别为 1、1、4、16；同四种 64 位 Rust 切片的 Sip13 轮数分别为 6、7、13、37。宽乘与 SipRound 单位不同，一次宽乘还可能拆成多个机器操作；缓存、重叠加载、吞吐、时延与调用者并行度均会改变耗时。由这些计数直接算纳秒、整机倍数或绝对最优都没有依据。

### Redis 与 Valkey 的对照

项目固定的 Redis 8.12.0 在启动时取得 16 字节随机数据种子，SDS 键进入字典散列，其 `siphash.c` 为 1-2 轮。Valkey 9.2.1 的主键表则指定 `sdsHashConfigurableSeed`，同样进入 1-2 轮；未设置 `hash-seed` 时采用进程随机种子，显式设置后依配置派生，内部表的种子另计。它们的选择说明短键与对手模型会影响设计；不能单凭竞品轮数就认定 Nazo 降轮的安全合约等价。没有在这些系统上做新吞吐测量。[Redis 字典](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/dict.c#L103-L122) · [Redis 轮数](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/siphash.c#L18-L32) · [Valkey 主键表](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/server.c#L698-L710) · [Valkey 种子](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/server.c#L8133-L8142) · [Valkey 轮数](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/siphash.c#L18-L32)

## 复现与证据身份

证据包以 `REPORT.md` 保存本文。冻结研究输入、原始逐轮数据和已执行二进制都有对应清单。重新编译时路径及工具链可能改变 ELF 标识；本次实际 ELF 已随包提供。哈希、布局、CPU、尾延迟四类结果都可分别重算。

| 内容 | 在证据包中的位置 |
|---|---|
| 生产源码身份、上游各算法与竞品的版本和 Git blob | `upstream-sources.tsv`、`address/input-blobs.json`、`address/hashbrown-blobs.tsv` |
| 历史干预与标签计数，三份原始文件、复算脚本 | `history-evidence/` |
| 共享前缀主实验、整键反例、到达流补证的 Rust 源码、ELF、原始 CSV、频数分布和试运行 | `prefix/`、`prefix/dense/`、`prefix/stream/` |
| 32/64 位投影证明与反例、工程生成脚本、每个位置的原文、分配字节、测试日志、被撤销的首版 | `address/` |
| 逐项校验与最短复现命令 | `SHA256SUMS`、`README.md` |

主读实验 ELF 的 SHA-256 为 `a9a29a727875fe76dccd8c3e2e80adb2f77265e511bcf6f530af0a07f17e9b12`，整键对照为 `5cc1ed1a3bcc5212ebcfabd97009b3af9d073bcb755b1fe3becb10c59b35ab7c`，流式补证为 `55ed246cc36b76bac68f07989afe9456a9ecf696b65e4a8af3390b1e19fd0a3e`。地址位最终基线测试 ELF 为 `d345115f0376e8995911243f39d0e1247f4121be3e4923d741b57992d8f598a1`，最终一致投影测试 ELF 为 `2b891392ed1a622406f8dc76c882d48f0c3cfb1075233d0544f1f01d166489bd`。

公开历史中存在缺少原始 ELF、HDR 及完整回执的阶段；能追回的部分和未取得的材料均已标出。没有把历史汇总称作在本基线上重新测得的数据。默认算法替换、跨微架构稳定收益、长期稳定性、服务端到端性能以及与三家竞品的全面等价领先均未由本轮建立。
