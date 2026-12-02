# #92 最终源码、合同与证据审计

2026-12-02（Asia/Shanghai）。唯一候选 **3c439011f05ada6fac7a11abcede1ac4f17c712d**，Draft #92，生产基线 **5498d2ee9c779de99644a19342225681ce82d7e4**。本次只增加审计资料及审计 CI；不修改冻结对象、不合并 main、不新增研究员、不重跑性能或已充分覆盖的故障实验。

**最终技术意见：在既有原生接口前提和 docs/RELIABILITY.md 的故障模型内，没有发现 #92 新增的运行时正确性或架构阻断缺陷。支持显式、实例级 Write 的条件性阶段采用，不授予全面非回归或竞品全面替代资格。**

**独立签署决定：拒绝将本次署名作为“与作者无关的 V 独立签署”。** 本 Codex 历史上下文参与了候选工程及 fe836dc1 汇总，重新分支、重新执行核验或改称 V 不会改变这个事实。本次签署的是下面明确范围的最终技术审计意见；不冒充另一审计主体，也不替产品所有者作生产决定。这是身份资格的拒签，不是发现运行时缺陷后的技术拒绝。没有以等待更多实验代替本轮结论。

## 1. 权威身份与证据归属

| 层次 | 固定对象 | 本轮处理 |
|---|---|---|
| 生产基线 | 5498d2ee9c779de99644a19342225681ce82d7e4 | 回读 main，未变 |
| 冻结实现及作者证据 | 3c439011f05ada6fac7a11abcede1ac4f17c712d；实现父提交 ce422b49 | 核验181文件冻结清单、根锁及生产差异 |
| 作者测量 | 220定向+18诊断、19故障、5 RESP | 保留原身份与门槛，不重跑、不改名 |
| U 独立性能 | **6fe11ad23aa1f4e358505d96da06a9dda0416ab2** / research/u21502 | 继承已接受的独立结果；不替代正确性证明 |
| C 汇总与交错补证 | **fe836dc19fd18530ec070e8b8954ff755b4ee3fa** | 不能改记为 U/V 自身执行；离线复核五项事件与保留镜像 |
| S 最小合同 | 原报告 + [completed 前缀补充签收](../reliability-acceptance-92/inherited/S-prefix-addendum.md) | 原 next_ticket 模型不再作为更强强制门槛 |
| 本次终审 | audit/final-reliability-92 | 只读源码与证据审查，署名为本 Codex 历史上下文 |

根 Cargo.lock SHA-256：`9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02`；Rust 1.100.0、Edition 2024。Cargo.toml、Cargo.lock、原生 Store、时钟、RESP 解析器和 reactor 相对 main 字节未变。src 仅 commit.rs、durable.rs、journal.rs、lib.rs 有差异；其中大量是新增类型/测试。实际测量 ELF 与最终源码的差异继承原取段收据，不冒充重新构建的相同文件。

作者精确 ELF/源码归档 SHA `bf48e30c43d89aea28f6ad50bdc821da80b7572c9f6fe055e1ffc953f089c6f6`。五项交错原件归档 SHA `4af447492bf4546948b8a79d4b0afa8c418db6276c9af4c4ceb7b65c9d3e86c6`；其中实际控制 ELF `3df78fc3afa8ab2e714e37b6bbb9fa0f306c323941d1810da19742742e819f42`，不是性能 ELF。

## 2. 十三项最终裁决

下表“通过”是相应技术范围的审计意见；不隐含本审计人与作者独立。

| # | 资格 | 明确裁决 | 范围/条件 |
|---|---|---|---|
| 1 | 独立源码身份 | **对象身份通过；审计人独立身份拒签** | 固定树、锁、ELF角色可核验；fe836dc1 是 C 补证，U 为6fe11ad2 |
| 2 | 独立正确性 | **不签发独立身份资格；限定技术正确性通过** | 源码不变量、既有故障与交错证据相互一致；不是通用形式化证明 |
| 3 | 最小架构 | **通过** | 复用单 WAL、帧、票据和原生核心，无新线程、后端、全局索引或逐键可靠性域 |
| 4 | Memory 原语义 | **通过** | Store机制/布局不变，普通内存不执行WAL；实际性能仅继承U定向资格 |
| 5 | Sync 原语义 | **通过** | DurableStore 为 true 实例；完整批次同步成功后才允许发布；原格式及首错处理不变 |
| 6 | WriteStore | **通过，限定公开合同** | 完整帧 OS 写后发布与成功；无每笔稳定确认；已发布状态不因后续失败倒退 |
| 7 | 显式屏障 | **通过，最低 completed 前缀合同** | 绑定实例，至少覆盖捕获前缀，可顺带后缀；不承诺截止时间/公平性/持久水位 |
| 8 | 服务接入 | **通过，现有有界 loopback 服务范围** | Write显式启动、真实执行后回复、首错抑制连接后缀；有背压，但I/O/维护可阻塞其他连接 |
| 9 | 格式兼容 | **通过** | NZSTATE1、长度/反码/CRC、Postcard操作表示与原恢复器未变；同类型同schema互开 |
| 10 | Checkpoint/退休 | **通过，现有同步假设内** | 全分片锁→新文件同步→rename→目录同步→替换fd；旧票据仍覆盖同实例逻辑历史 |
| 11 | 故障恢复 | **通过限定模型；更强资格不授予** | 健康OS保留的进程故障、合法前缀/可识别短尾与拒绝完整坏帧；无物理掉电/介质修复/反回滚认证 |
| 12 | 阶段生产采用 | **条件性支持，不自动批准** | 显式Write、保留默认Memory/Sync，接受性能和维护边界；作者独立性要求若仍强制，本签署不能满足它 |
| 13 | 未获资格 | **明确不授予** | 全局无回退、全部负载稳定SLO、竞品全面等价领先、G3任意资源恢复、自动长期资源上界及物理掉电证明 |

#92 的里程碑采用不以全面超过三家竞品为前置门。以上性能限制是产品风险输入，不是要求开启新架构或无限补实验的理由。若产品需要真正不同作者的签署，应使用既有独立身份的审计结果；本轮没有新建或冒充该身份。

## 3. 关键链路推导及证据

### Memory 与最小执行机制

[Store](../../src/store.rs)、[批量核心](../../src/store/batch.rs)、[固定时钟](../../src/clock.rs)与基线未变。新增持久类型是 `PersistentStore<K,V,const SYNC:bool>`，`DurableStore=true`、`WriteStore=false`。持久对象沿用 inner/journal/可选 clock，Committer沿用原state/condvar/failed；普通Store无新字段、票据、分配、锁或持久分支。服务现有命令仍按原 Engine 泛型执行；Memory 的 MAY_BLOCK=false，不新增持久计时。新增NZ命令的识别是已启用服务功能所需行为，不能推广成“整个ELF大小与运行时间绝对不变”。

### Write、Sync、发布与错误

[commit.rs:40](../../src/commit.rs#L40)在同一mutex内分配递增票、追加pending；唯一journal所有者取当前队列对应的最后票，再写出**各自独立帧**。[journal.rs:113](../../src/journal.rs#L113)用现有write_all写头和payload；false不同步，true在整批之后sync_data。失败不推进completed；成功在提交锁下设置completed并归还journal、唤醒等待者。

[store.rs:505](../../src/store.rs#L505)和[store.rs:586](../../src/store.rs#L586)持有所需分片写锁，调用before_publish成功后才改变可见状态。批量删除在锁内暂取记录，其Removals在commit失败/展开时恢复；锁外读者不能看到这个暂态。每个事务仍单独编码，合批不是把命令融合成另一语义。N=0/全Keep早返回，无无锁空事务追加来破坏checkpoint排他假设。

因此正常成功为 Write W→V→API R；Sync W→D→V→API R。连接在execute成功后才构造成功RESP；网络断连可丢ACK，不能反推事务未写。一次错误可能在完整写甚至真实同步之后返回；不能用Err证明没有落盘。

首错通过Release/Acquire failed标记拒绝之后准入、清理pending并唤醒等待者；Leadership展开也归还journal并毒化。已有成功批次可能尚有未发布调用；已准入回调可与另一分片错误重叠。修改方法的最终健康检查可能令已经发布的调用返回Err；这符合不确定结果合同。新回调不在已观察到失败后执行；原先回调外部效果不回滚。Memory不承担该故障状态机制。

### 固定前缀、依赖与单调性

[durable.rs:37](../../src/durable.rs#L37)的receipt私有owner借用与sequence固定在一个打开实例，不能靠整数伪造另一库/重开票据。捕获点是提交锁下读取completed，不是函数入口墙钟时刻，也不是最大已准入票。任何捕获前已成功返回的持久修改已满足ticket≤completed；仍在编码/排队/写入的调用可排除。已写整批也可能包含尚未发布或尚未回复的调用。

sync_prefix独占journal，任何捕获目标已写入此前文件历史；同步持有期间没有另一写者或未协调换代。receipt的sequence不参与I/O筛选，因为同一journal只能追加，或由已稳定的等价checkpoint承接历史。一次成功确认至少目标，不承诺恰好截断于目标。completed单调递增，checkpoint不重置；重新打开从0开始属于另一个借用域。多屏障顺序执行真实同步可保守重复，不必增加持久水位字段。旧成功证明不因后续错误撤销；失败后重调旧receipt会报错，不是返回历史确认账本。

同实例事务读取前驱时，前驱须先发布并释放相关锁，其W/提交票已经在先；后继追加在单WAL之后。跨片事务同样保护读依赖键，且单帧完整校验/解码后才能恢复；合法幸存前缀不会形成“有依赖者无前驱”。外部通道和跨实例没有额外事务保证。TTL是既有绝对期限与可信时钟合同，不用新增同步代替时钟前提。

### Checkpoint 与退休

[durable.rs:420](../../src/durable.rs#L420)先按全局分片顺序取得全部写锁，包含所有已发布状态；此前追加者须先退出其锁，之后不能有修改追加。屏障无分片锁，故checkpoint等待屏障归还journal没有反向锁依赖。反向屏障等待checkpoint完成安装，然后得到新journal。新文件完整编码、文件同步、原子换名、目录同步成功后才归还新fd；rename后目录错误导致失败封闭，不能继续对旧fd写入并确认。

旧receipt在checkpoint后确认的是包含或被后续状态合法覆盖的历史，不是要求旧值仍可读。只需要当前持久恢复点时直接checkpoint即可，不需要额外前置屏障。维护持锁、双文件占用、序列化、全量有效值/索引驻留均有成本，没有隐藏退休或内置自动回收保证。

### 原生核心及恢复

保持K:Eq+Hash及持久Serde约束，不新增Clone/Send/Sync要求；借用回调无法越过guard/lifetime带出引用。默认安全RandomState未替换。静态事务拒绝重复逻辑键；动态读保留位置/重复，批写最后值胜出、批删按唯一键计数；全哈希碰撞仍通过Eq区分。分片按全局顺序上锁；FnOnce不重试。

Change和用户结果在guard之前声明，受支持的编码失败/回调展开先解锁再析构暂存对象；成功替换/删除在所有相关锁释放后退休原生对象。已存在的Hash/Eq/Drop不panic不重入、闭包不重入、内部可变性不回滚限制保持。不能从这些限制推出“任意Rust代码都可回滚”。既有碰撞、所有权、锁外析构和线性化测试的范围见下方索引，不重复其充分实验。

恢复按帧校验长度反码、CRC，再完整Postcard解码并拒绝剩余payload字节；逐帧应用在未返回的私有Store中。成功open之后才对外可见，不暴露半帧状态。会构造历史已覆盖/已过期Value；因此G3外部资源恢复、历史构造副作用没有解决。仅支持可识别短尾截断；足长坏CRC拒开，不跳洞取后续好帧。已有测试覆盖短尾修复→新写→第二次重开，不需要重复。旧有效文件被整体替换不能被CRC证明新鲜。

### 服务合同与背压

启动不传目录为Memory，传目录默认Sync，只有显式write选择Write。NZSYNC/NZCHECKPOINT在底层返回后回复OK，Memory返回禁用错误。执行错误丢弃本命令可能构造的回复，发MISCONF并关闭该连接，不执行其后继命令。此前成功回复不被撤销。协议PING等不读状态命令不是故障库可读性的证明。

连接数1..512、输入frame、bulk、每轮命令数和输出批预算保持，未发送回复时只关注输出、不继续接纳执行。10秒部分输入/无进展等待是当前服务边界，不能承诺受阻I/O时仍准点响应。一个journal同步或checkpoint可以阻塞其他连接；背压不等于I/O隔离，也不等于全库内存/磁盘上界。没有新增每秒自动稳定、Redis WAITAOF兼容或分布式保证。

## 4. 五项补证的独立复核范围

本次运行的是[离线核验程序](audit.py)，不是重复五次引擎实验。它核对唯一TID、实际futex syscall、hold/release/完成顺序，关联每个屏障完成与**同TID、正确inode、成功返回**的fdatasync；再读取保留的原WAL，独立解析NZSTATE1与本fixture的Postcard u64/Vec表示、校验CRC并重放最终值，确认首次重开副本与原件相同。结果见[evidence/offline-audit.json](evidence/offline-audit.json)。

| 原控制 | 复核成立的事实 | 不扩大为 |
|---|---|---|
| Write完整写前 | 同键原子读实际等待，独立冷读进展；放行前无新ACK/完成前缀，之后两键均2 | 任意故障/对象的完整证明 |
| Sync同步前 | fdatasync成功返回早于两键读到2和写返回；等待期间冷读进展 | 物理介质真实掉电认证 |
| completed前缀 | 在途写被排除，第二receipt固定旧目标；写成功后捕获增大 | 最大已准入票、动态队尾或硬公平性 |
| 屏障→checkpoint | CP实际等待，随后目录同步/换代；旧、新receipt作用于新文件 | 所有调度公平性和持续负载 |
| checkpoint→屏障 | 目录同步完成后，屏障实际同步新inode；原件恢复值3 | 只凭持有旧fd也能确认新代 |

两个旧驱动失败保留（selector文本缓冲、wchan被屏蔽）；不是候选失败。新增离线脚本初次试运行将二进制fixture也做CRLF归一化，造成身份断言失败；修正为先比较原字节，文本才接受工作区换行差异后通过，不改变任何原始证据。

## 5. 发现及最小必要处理

**DOC-1：WriteStore继承的若干公开方法注释仍无条件声称同步。** [durable.rs:288](../../src/durable.rs#L288)、[347](../../src/durable.rs#L347)、[366](../../src/durable.rs#L366)、[381](../../src/durable.rs#L381)分别描述expiration、批量写/删、事务为synced/follows sync，但同一实现被WriteStore=false使用。实际journal false分支不执行sync_data。最小复现是查看冻结源码这些注释及false分支；无需制造I/O故障或重跑性能。

这是公开保证表述不一致，不是引擎提前发布/漏同步缺陷；顶层WriteStore和RELIABILITY.md已准确区分。**受控阶段采用须明确以完整可靠性合同为准；不建议带着这些过强方法注释无条件公开推广。** 给F的最小修正范围是上述共享方法文档改为“达到实例选择的写入/同步合同后发布”，不更改API、格式或执行路径；在后续单独提交做文档增量核对，不修改本冻结对象。不得通过给Write强加同步来迎合旧注释。

未发现需要重构或新算法的运行时阻断反例。没有因单次不利性能或缺少不需要的更强设备保证否决里程碑，也没有隐藏文档、身份和性能限制。

## 6. 采用条件与全部未获资格

1. **选择合同**：显式Write的成功仅表示W→V，业务需要D时主动确认前缀或checkpoint。没有内置硬RPO、自动周期、长期空间/RSS上界；维护停顿和同步成本必须承担。默认Memory/Sync保持。
2. **错误与恢复**：接受失败封闭、Err结果不确定、无ACK完整事务可能恢复、完整坏尾可能拒绝整库。进程崩溃保住内核页缓存不是系统/掉电认证；原同步保证继承OS/设备诚实完成假设，不新增专用设备要求。
3. **性能风险由产品决定**：保留作者Memory吞吐−10.3%、CPU/op+24.6%、P99.9+46%；排序反转不撤销它们。U六对Memory吞吐/CPU中位通过，仅定向资格；Sync正式尾部中位通过，仍有单轮P99.9+66.7%、P95/计时吞吐不利。没有完整引擎全面非回归证据。
4. **范围**：保留G3、可信时钟、全量历史扫描/有效值驻留、服务inline阻塞、跨实例依赖、协议兼容子集；不承诺普通应用没有要求的更多保证。
5. **签署和发布**：本技术意见支持条件性阶段采用，但不提供独立作者身份，也不替产品所有者批准。DOC-1公开文档风险需明确处置。无需等待三家竞品全面领先，也不因此授予该资格或再开性能专项。

[U原报告](https://github.com/nazozero/nazo-state/blob/6fe11ad23aa1f4e358505d96da06a9dda0416ab2/research/u21502/REPORT.md)与[完整数值/不利轮汇总](../reliability-acceptance-92/REPORT.md)保持权威数据来源；本轮没有新增性能样本。原220、18、19、5及双CI均保留。CI只证明相应步骤和测试执行，不替代上面的合同论证和资格边界。

## 7. 证据索引和CI身份

| 要回答的问题 | 固定源码/证据 |
|---|---|
| 默认语义与公开限制 | docs/RELIABILITY.md；README.md:108；docs/semantics.md |
| Write/Sync分支、票据、首错与唤醒 | src/commit.rs:40–174；src/journal.rs:113–141；tests/write_contract.rs |
| 原生发布、碰撞、锁外析构 | src/store.rs:432–719；src/store/batch.rs；tests/native_lifecycle.rs、transaction_retirement.rs、owned_many.rs |
| 借用、重复、全碰撞与TTL一致时刻 | tests/read_many.rs；tests/ttl.rs、ttl_durable.rs；src/clock.rs |
| 事务序列与无半状态 | tests/linearizability.rs；tests/write_contract.rs:123；五项控制 |
| 同步失败、短写、EIO/ENOSPC、首错服务后缀 | tools/acceptance/check_write_contract.py及probe；crates/nazo-state-server/tests/linux/write_contract.py |
| 换代、二次重开、安全退休 | src/journal.rs:155–245、361；tests/persistence.rs、directory_sync_retry.rs；两项换代事件 |
| G3与历史失败反例 | 原S报告及补充签收；既有#49/#74/#90结论不撤销 |
| 作者CI | 46851863130 / 46851871512，head=3c439011，success |
| U独立冻结CI | 46854359451，按U不可变报告继承 |
| C证据分支完整CI | 46860268837，head=fe836dc1，success；其生产源码与3c439011相同 |
| 本终审CI | 仅运行离线源码/事件核验并保留JSON，不再次运行引擎/性能矩阵；最终run与head固定在#91/#92终审评论 |

C证据分支CI原始ZIP SHA `84244c30a3593489c0efa3e636cd688e1bab063b809de74d1e189ea5afad92e2`，本轮验证head、成功终态、19故障及5RESP收据。此前清单CRLF失败也保留，不算候选失败。本轮程序与终态可由[REPRODUCE.md](REPRODUCE.md)复算，不需新容器或修改冻结源码。

