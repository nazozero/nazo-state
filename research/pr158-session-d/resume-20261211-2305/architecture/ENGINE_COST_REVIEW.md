# 会话 D：Lua 最小成本与后续候选静态复核

记录时间：2026-12-11 15:12:57 UTC / 23:12:57 Asia/Shanghai。
源码基准：`d5d228eece661e71526b4154a62ac390d3458260`。
继承证据：结果 ref `b2c44a79e1aee7b8143e525c67daad0fbec15564` 的精简检查点、架构及 bridge 报告；另检查 EVALSHA identity ref `79c3eb53cead5c97f9b92aca40cd273b2f5b3cf2` 的 `script.rs`。

**范围：只读源码分析；没有构建、产品实验或收益证明。没有修改产品。** 当前 A 组合的 EngineSource/View、中性 runtime/RDB 与统一能力 owner 仍由 A 负责。这里的行号是冻结 d5d228ee；不得把这个独立旧父当作 A 的最新整合树。

## 1. 主要判断

现有两个真实断点（completion-count 原始正确性审计及完整生命周期性能、EVALSHA identity 的端到端研究）应先闭合。源码复核没有找到足以跳过这些验收并直接换引擎的依据。

在它们之外，**精确脚本 LRU 的线性扫描是一个未见已做或已否决、改动边界较小的独立候选**。真正共享不可变编译结果则是后续引擎研究方向，但不能直接共享现有 `LuaProto`，也不能把 binary loader 当作零成本。

旧 lazy worker 整链、FCALL selection、completed host cleanup 及暖 COMMAND 目录实验的反例不重开、不抹去。borrowed arguments 已完成研究，下面的回复侧议题不是它的重复实现。

## 2. 当前一条脚本路径实际支付什么

| 阶段 | 实际来源 | 必需工作与可消除部分 |
|---|---|---|
| 定位源码 | `script.rs::Cache/lookup/remember` | 脚本身份、LOAD pin、500 项 EVAL 精确 LRU 必须保留；每次扫描整个 LRU 不是语义所要求。EVALSHA identity 候选仅消除重复对源码求 SHA1。 |
| 建立执行环境 | `script/vm.rs::create` | 用户环境、宿主回调、预算与取消控制必须拥有正确生命周期；固定程序重复编译已由独立 bootstrap 候选处理。不能把首次创建费用从启动移到调用后称其消失。 |
| 解析及编译 | `script.rs::Prepared::new`、`script/vm.rs::compiled` | 当前每次 EVAL/EVALSHA 新 VM、文本编译。源码不变不要求再次词法/语法分析，但当前编译产物含 heap 引用，复用需要另一个表示。 |
| 参数/宿主互调 | `script/vm.rs::invoke_inner` | KEYS/ARGV 的 Lua 可见值、ACL/arity/只读/路由、借用有效期不能省；参数最终缓冲已由 borrowed 候选研究。回复目前先编码 RESP，再构造 `Frame`，再转成 Lua 值。 |
| 执行与中断 | VM 调度、`Running::check` | 指令语义、当前 PC、预算、BUSY/KILL、coroutine 恢复必须保留；count-only hook 已有独立证据，不重复发明。 |
| 原子提交 | `script.rs::run` | 原生 ScopeRows/Staged/WAL/发布边界是唯一数据语义；解释器替换不会自动减小这个作用域。当前 VM 构造与编译位于 `command_scope` 内。 |
| 完成/保留 | `Program::Eval`、`Library::live` | EVAL VM 每次销毁；同库 FCALL VM/upvalue 保留。不能用共享 FCALL 生命周期直接替代 EVAL 隔离。 |

用于归因的静态分解是 `T = T_admission + T_cache + T_VM + T_compile/load + T_run + T_bridge + T_native_commit + T_completion`。它不是测量结果；锁占用会把部分成本传播到普通命令 P99，因此必须同时看整个调用和普通控制。

## 3. 优先级一：精确 O(1) LRU 与固定尺寸身份

`script.rs:83–86` 是 `HashMap<String, Arc<[u8]>>` 加 `VecDeque<String>`；`285–311` 在 remember 和每次 EVALSHA lookup 中执行 `iter().position`，然后 `remove(i)`。即使命中的是 LOAD 固定项，当前也先扫描可淘汰项；未命中也先扫描。lookup 还创建 lowercase String。EVALSHA identity 版本仍保留这组逻辑。

**最小设计方向：** 一份 cache entry 保存 source 和可选 LRU 槽；可淘汰项使用最多 500 个惰性分配的节点，节点含 key 和前后索引。hash map 找到 entry 后在常数次节点更新内移动到队尾。LOAD 固定项没有节点。保留当前互斥与整个 cache 的所有权，不引入第二套目录或全局缓存。

节点索引可用有界整数；固定容量数组不得直接嵌在 `Scripts` 中，使未用 Lua 的完整功能构建承担 500 项常驻空间。可先保留 String key，将算法差异与表示差异拆为两个提交；是否进一步改用 SHA1 的固定 20 字节键，应由端到端及内存结果决定。直接将 eviction 换成扫描最旧时间戳只是把成本转到 miss，不能用命中结果冒充总收益。

语义门需要覆盖：

- EVAL 新增、命中、500/501 边界与精确淘汰顺序；SCRIPT LOAD 把未固定项变为固定项；对已固定源码重复 EVAL 不重新加入 LRU；多次 LOAD 不重复节点。
- EVALSHA 的现有 ASCII 大小写接受方式；SCRIPT EXISTS 当前直接按源码目录的精确字符串键查找，不能顺手改成大小写不敏感。无效 UTF-8、错误长度、非十六进制、未知身份都保留当前错误。
- FLUSH 清空全部 cache、配置重置及与原子脚本作用域的排序；活动执行持有 source 时，清空不提前释放它。
- 冷 miss/长期 churn/固定项与可淘汰项混用/1、几十、500 项；随机和热点位置要由预先定义访问序列覆盖，不能只测最后一项。
- 与原有完整功能 Embedded/TCP 框架配对；短脚本、长源码、原生命令密集、普通 GET 控制以及冷启动/保留容量都记录。算法微基准只能定位，不是采用结论。

复杂度下降是源码事实；当前尚无收益数值，短脚本里 VM 创建可能完全盖过它。

### 有界节点的详细设计及占用反证

在后续纯布局核对中，使用本机 Rust 1.100.0 对独立类型执行了 `size_of`；这不是产品构建或性能实验。原始小程序与输出在本目录 `cache_layout.rs`、`cache_layout.txt`，收据为 `cache_layout_receipt.json`。

| x86-64 实测类型 | 字节 |
|---|---:|
| 旧 map tuple `(String, Arc<[u8]>)` | 40 |
| String key 加 `Entry { source, recent: Option<NonZeroU16> }` | 48 |
| inline `[u8; 40]` key 加同 Entry | 64 |
| `Box<[u8; 40]>` key 加同 Entry | 32 |
| `Recent { hash: [u8; 40], prev: u16, next: u16 }` | 44 |
| 旧 Cache header | 80 |
| Box key/Vec 节点及四个 u16 的新 Cache header | 80 |

只给旧 value 增加 slot 会使所有 pinned entry 多占 8 字节，即使没有任何 LRU 节点；这是真实反面，不能因常见 500 项 unpinned 时节省重复 hash allocation 而忽略。改成 inline 40 字节 key 也不能保证所有 map 容量阶段省内存：tuple 从 40 到 64，多 `24 × bucket_count`，只省 `40 × live_entries` 的 key heap；刚扩容、装载率低时这部分可变差。

最低复杂度且不依赖装载率的候选是 **`HashMap<Box<[u8; 40]>, Entry>`**。key heap 的 40 字节仍保留，一次 boxed-array allocation 对应原来一次 String buffer allocation；map tuple 从 40 降到 32 字节，同时无需每个 Recent 再分配 hash String。它的固定键仍是原 lowercase SHA 文本，不进行十六进制数值解码。以上只是类型/容量账，不是分配器实际占用或全进程 RSS 结论。

节点 0 表示空；1..500 为 Vec 索引加一。Cache 只需 head、tail、free、active-count 四个 u16。free 节点复用 next 字段连接空闲链，不新增单独 freelist Vec 或每节点状态枚举。pin 一个可淘汰项时 unlink 并归还槽；反复 pin/新增只复用空闲槽。500 个 active 节点时直接回收最旧槽供新项使用，不临时创建第 501 个槽。Vec 按需增长；flush 仍整体 drop Cache，默认没有节点分配。

模型测试的独立 oracle 应保留父版 HashMap+VecDeque 算法，而不复制新 linked-list 实现。建议百万级多种子操作序列，分别设高命中、持续 churn、大量 pinned、频繁 FLUSH、长时间不 FLUSH 的分布；检查完整键集、每个 source 的首次内容、pin 状态、精确 oldest→newest 顺序、active/free 分割、双向链接一致性、slot 高水位与外部 Arc 生命周期。边界 0/1/499/500/501 和同 hash 不同 code 的首次内容保留应单独核查。纯模型正确性不能代替真实 EVAL/LOAD/EXISTS/FLUSH 协议门。

## 4. 优先级二：纯表示缓存，不能缓存现有 GC graph

`LuaProto` 不可视作可跨 VM 的只读字节码：`proto.rs:17–26` 的常量、子原型、名字及源码含 `GcRef`；`27–34` 还有可变 closure cache。`GcRef` 是 heap guard 下的 GC capability，clone 不增加一个独立 owner。公开 `Function/Table` 又通过 `RootedValue` 绑定其 Lua owner。把这些放入跨 VM 的 Arc 并不能解决所有权。

### 有限、可归因的第一级方案

只对服务器自己成功编译的文本保存完整、带调试名的可信字节；命中后仍为新 VM 加载独立 graph，继续装入当前环境与回调。外部 EVAL 输入仍拒绝二进制，字节不进入 Native/WAL 格式。现有固定 bootstrap 已验证了这个方向的一部分，但不能把其 64 KiB 固定对象证据推广成任意用户脚本缓存。

已有 `Function::dump(false)` 和 binary loader；这减少词法/语法/代码生成，**不会消除指令数组复制、常量解码/字符串分配、子原型和闭包创建**。`undump.rs:251–322` 明确逐指令、常量、子原型分配；`load_string_n` 还有普通临时 Vec。额外 cache 字节、并发生产者峰值、缓存命中时的 load scratch 和首次 miss 的 dump 成本必须记入总账。任何 loader 预算修订应独立于缓存优化；不以未计费临时内存换收益。

新缓存必须与同一 source entry 一起淘汰/FLUSH，有总容量上限，不对原本 unbounded 的 LOAD pin 再附加 unbounded compiled bytes。可选缓存分配失败需保留文本执行与原错误合同；sticky memory trip 不得重置。缓存 miss 首次完整调用、单次脚本、script churn 应作为主面板，而不是预热后才开始计时。

### 真正共享的第二级方案

`FrozenProto` 用普通 Rust 所有权表达纯结构：指令切片、标量常量/字符串字节、子原型索引、upvalue 描述、完整行号和局部变量调试信息。每个 VM 的 `BoundProto` 仅保存其 heap 内字符串/值、闭包/upvalue 与可变 cache，并引用 `Arc<FrozenProto>`。两层要由类型约束区分，不能把 raw GC 引用藏在 frozen 部分。

这能进一步消除指令/调试数组的每次复制，但需要修改 parser、VM 取常量、closure/debug/dump、GC tracing 与预算 accounting。当前 Lua5.1 在内部使用 synthetic `_ENV`，调试名也参与绑定，因此不能通过 strip metadata 得到成绩。多版本底层 crate、coroutine/yield/pcall、闭包身份、尾调用、预算错误以及 foreign heap 拒绝都需要回归。对这一层，当前证据只支持设计可行性，不足以在本轮承诺安全收益或排期。

## 5. 共享架构候选：回复访问与锁占用

### 去掉回复的中间 Frame 树

`script/vm.rs:646–659` 调用 `resp_codec::decode` 再 `from_reply`；`Frame` 的 Array/Map/Set 等各自拥有 Vec。嵌套聚合回复因此同时保留 RESP 字节、中间 Frame 容器与最终 Lua 表。一个共享解码 visitor 可以直接构造 Lua 值，先消除中间树；下一层才是统一原生命令 `ReplySink`，避免编码再解析。

这不是某几个 GET/INCR 的专用快路。需要复用同一 RESP 类型、错误、limits/depth 及内层 RESP2/3 的映射；不能另造不一致解码器。它涉及 C 的 framing 研究与 A 的执行接口，先协调 owner。若改动在 Lua-off 编译进普通请求路径，必须验证无额外成本；目前仅为共享接口提案。

### 缩短原子锁内的纯准备阶段

`script.rs:739–778` 在 `db.command_scope` 内调用 `Prepared::new`，从而包含 VM 构造/编译。单纯把整个 Prepared 提前会改变 EVALSHA 与 SCRIPT FLUSH 的顺序，也可能捕获旧库配置，不能直接搬出。

只有不读取当前配置、不改变 cache/随机状态的纯编译 artifact 才有机会在锁外准备；进入作用域后仍必须核对当前 source 身份/代际、执行当前 admission、装入当前环境，并在同一作用域完成 cache 可见变化。重验证失败必须保留原顺序及错误边界；FCALL 持久 upvalue 不允许 speculative rerun。此方向会增加验证工作，需观察总 CPU 与普通并发尾延迟，不能仅报告锁内时间下降。A 负责选择共享协议。

## 6. 为什么目前不优先 VM 池、NaN boxing 或新执行器

- VM 池不只复用栈：必须恢复 GC stop/pause/step 配置、环境、scope callback、预算、错误状态、coroutine、registry 与所有外部 roots；用户可调用 collectgarbage/gcinfo。FCALL 可持续的 upvalue 不意味着 EVAL 可持续。逐次强制 GC 或保留高水位可能把 CPU/内存换一个位置。
- 当前 `LuaValue` 是 16 字节形态，并有 x86 store-forwarding 的独立访问实现。NaN boxing/索引句柄可以改变密度，却涉及完整浮点 bit 行为、指针/句柄范围、各平台及 GC 所有权，不能从宽度直接推出更快。
- piccolo/rilua 既有边界核查保留。重新适配标准库、预算、scope callbacks、ACL/路由、中断、错误与持久化后才能比较；没有获得足以优先整套替换的现阶段端到端证据。

## 7. 推荐交接顺序

1. 完成两个已启动研究，不重复产品实验。
2. 若继续新增生产候选，先单独实现并验证精确 LRU，算法与 key 表示分开，普通路径与全部不利结果保留。
3. 基于真实 profile 决定 parse/load 或回复转换哪个占比足够；再选一个有限候选，而不是同时改编译器、GC 与 command ABI。
4. FrozenProto、共享 ReplySink、锁外纯准备只交 A 协调设计；没有完成实际语义和完整性能门前继续 HOLD。

## 源码出处

- [脚本目录、缓存与原子作用域](https://github.com/nazozero/nazo-state/blob/d5d228eece661e71526b4154a62ac390d3458260/crates/nazo-state-server/src/script.rs)
- [VM 初始化、编译与宿主桥接](https://github.com/nazozero/nazo-state/blob/d5d228eece661e71526b4154a62ac390d3458260/crates/nazo-state-server/src/script/vm.rs)
- [LuaProto 表示](https://github.com/nazozero/nazo-state/blob/d5d228eece661e71526b4154a62ac390d3458260/crates/nazo-lua-types/src/proto.rs)
- [公开 rooted API 与编译/导出](https://github.com/nazozero/nazo-state/blob/d5d228eece661e71526b4154a62ac390d3458260/crates/nazo-lua-runtime/src/lib.rs)
- [binary materialization](https://github.com/nazozero/nazo-state/blob/d5d228eece661e71526b4154a62ac390d3458260/crates/nazo-lua-vm/src/undump.rs)
- [原生回复中间表示](https://github.com/nazozero/nazo-state/blob/d5d228eece661e71526b4154a62ac390d3458260/crates/nazo-state-server/src/resp_codec.rs)
