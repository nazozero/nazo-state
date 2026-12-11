# D：Lua资源按需的原生owner叶候选

记录：2026-12-11 16:38 UTC。基线为A `7b434a55b2d6718453ed5857234efed7c9eda8cb`，承接A同意的最小独立leaf（#158评论7626614504），不修改PR head。

## 当前状态

仅完成源码实现、独立源码审查、rustfmt解析及静态身份检查。**未编译、未运行新增产品测试、未测性能，不可写为通过或直接采用。** 旧lazy整体、completion计数及exact-LRU缓存三个研究都未混入本叶。首次启动与关闭的资源窗口已用既有active mutex修正并提供真实正反例源码；共同公开合同及完整首次激活面板将用不可变新版本验证。

## 资源与所有权

`runtime::bind`和`work::install(Arc<E>, &Arc<Waiters>)`签名不变，EngineSource/View、中性RDB、统一Native store、原子作用域和WAL发布次序不变。install登记现有Arc的安全trait object，没有新Box/native store克隆，未创建channel/thread。私有WorkerSource只在worker入口调用一次，View仍在实际线程内部通过原with_engine借用。

第一次成功claim后的dispatch执行冷启动，成功发布sender后立即清空factory的额外source lease；后续直接读取sender，不重新取factory mutex。factory保存Weak<Waiters>，不形成强引用环。尚未发布sender的启动失败保留registration供下一次重试，错误分支先drop待执行连接/Permit，再release/wake。已运行worker panic后的closed sender行为保持，不声称自动重启。新时点下线程启动错误发生在首次激活而非server bind，这是按需生命周期的显式变化，需要真实验收，不能称两者构造错误时点等同。

busy、脚本cjson Config、函数目录Config及跨调用Random四个Arc分别用OnceLock按需创建。未创建的Config reset保持未创建；已创建Config在原Arc上reset，已有callback仍观察同一对象。Random只初始化一次，SCRIPT/FUNCTION FLUSH不重置序列。空HashMap/Mutex/Vec的inline默认状态仍存在，不声称构造CPU为数学零。

每reactor completion容器首次dispatch才创建，之前没有该Arc和空队列mutex轮询；用过Lua后保持原take行为。本叶没有d5的pending计数，也没有AtomicBool-ready提示。新inline owner更大、Lua热路增加OnceLock读取、首次activation增加线程启动延迟，这些全部属于待测成本，不以少四次分配或少一个线程直接推出全局帕累托。

## 已完成的静态核验

- 六个生产文件改动（新增Shutdown冷helper）；native runtime/EngineSource/function catalog、Cargo定义/锁逐字不变。
- 原while-recv worker主体在忽略缩进后逐字相同，包含receiver先关闭、release/wake、panic处理和真实step。该源码比较不等于rustc expansion或ELF同一。
- 两个旧单测原本手工安装closed sender，现同时标记factory为已注册/已消费，使人工状态符合真实生命周期；其原断言均保留。busy读访问只按新借用方法机械适配。
- 独立审查没有发现额外强引用环。成功启动后factory=None是必要边界；若factory长期保留source，会使原panic后的source释放断言失效。
- 新8项私有/公开行为测试源码已提供：未用资源、登记后零worker入口与drop、一次启动错误/EOF/Permit/同registration重试/热复用、未用catalog reset、已有cjson callback reset、跨EVAL/FCALL/两种SCRIPT FLUSH/FUNCTION FLUSH的随机序列与runtime隔离；真实step→SHUTDOWN NOW→首次dispatch拒绝；真实SHUTDOWN SAVE发布I/O失败→恢复准入→首次Lua成功。只计测试源码，不计通过。

实际格式工具rustfmt1.11.0-stable，非Rust类型检查；本机没有产品编译、产品进程或性能实验；仅在共享flock独占下以Rust1.100.1对两段标准库语言probe执行metadata类型检查，保留E0499及修正通过，不能替代Rust1.100.0产品门；G已释放锁，但后续重验证仍使用隔离runner。源/静态收据见lua-on-demand-native-static.json。

## 冷启动与终态关闭

A已在#158评论7627258331同意这一处共享边界。`Shutdown::with_start`仅在sender尚未发布时使用既有active mutex，把stopped检查、spawn与sender发布放在同一guard下；`finish`已用相同mutex发布STOPPED。closure不回取active、不等待worker执行，只完成同步冷创建和发布。原已启动热路直接返回sender，不新增关闭读锁。PREPARING/WAITING/FINISHING不提前拒绝，因为实际保存失败后可以恢复准入。

原本地草案d8927a7的真实源码反例是owner已claim/offload但尚未dispatch时，其他连接已完成SHUTDOWN NOW；旧草案仍会首次spawn，worker随后因closed不执行Lua。这里修的是资源生命周期窗口，不是已观察的数据错误。真实测试源码配合同源单点撤销STOPPED check的指定失败控制；并补真实SAVE目标被非空目录阻挡、发布失败清理后首次Lua恢复的正控。对并发另一方向的覆盖仍为同mutex线性化源码证明，不冒称已运行全部交错。

独立工具21个对抗控制已实际通过，初次marker行范围off-by-one及先前控制输出保留。默认发布11个exact（8新+3既有worker）和单点negative的实际ELF/profile/源码恢复规则见lua-on-demand-resource-correctness.md。工具控制不替代产品类型检查、运行或性能。

## 后续验收

共享公开trace将覆盖RESP2/3×Embedded/TCP×Memory/Write/Sync、缓存/函数/原生写错误前缀与正常重开，并与基线使用同一源。候选新增资源/失败门与共有语义门分开记录。真实完整功能研究必须计入构造至首ACK及关闭、普通流量中的首次激活、热Lua与普通控制、全进程CPU、stage内存和足量普通请求尾样本；少量独立冷事件不能宣称p99。父与候选采用同一实际feature/profile/ELF绑定，AA全门先于AB，失败/全部不利对原样保留。本研究与私有资源门采用当前A默认发布ThinLTO/debug1/CGU1；A负责最终组合验收。

## 首次捕获修正

发布e97后复核发现cold closure同时捕获factory外部的可变starter借用及对factory的写入。独立语言probe确认E0499；后继改为closure前只以as_ref取得独立shared Arc，closure内才as_mut取得starter。生产顺序、关闭fence、热路径、所有测试与实验合同不变。完整原型/修正语言输出见lua-on-demand-capture-fix，原e97及其实际CI保留。
