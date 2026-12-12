# #158 公共路径复核方法和反例

会话 H 在独立的 655 上做作者验证。A 选择集成范围。本分支没有给 #158 签署整体非回归或合并资格。此前的 338969e 没有带进来。

## 运行对象

- main 为 6b95449d493b72690265a5ec23ec0c7dcad1bf8e。fresh 是 #158 的 bbf4bf8bc3e8bc0b1d346f44b79352cefddc9c68。两者沿用上轮相同的实际 ELF，本轮重跑。main 尚无 #158 全部能力，比较范围只含双方交付同一结果的命令。
- foundation 为 efd5aa92c5e9ad20d27065c62de9636de919d609，树 7f1dec952db2a143b1da88cd40106b47eec66004。包含 bbf4bf8b 及 79a98d44 之前的 A tracking guard、H last_command 及诊断冷路径。repeat2 是同一个 ELF 的链接。历史工具固定在 18ac31ce42226e04e32a0f32d15d85aecbcce5af。取回该提交后，可在空目录执行 `H_PROFILE=1 bash /path/to/research/pr158-session-h-cost/replay.sh`。重建须使用完整 Git 仓库，保持工作目录为空。新 ELF 按实际构建记录，不保证换路径后逐字节复现。
- controls.json 保存相对父树的独立差异。hiobs 缩小观测报告路径。hgate 保留每条命令的 SeqCst 声明、复查及退出唤醒，普通准入打开时直接返回，相同 Activity 和脚本阶段交给控制路径。htick 在多键借用内共享访问秒数。htotal 为上述三项一起运行的树 46fee35bf1204f925fae6d92367e0fe9fe3203fe。hlane 是独立反例，未加入 htotal。
- 第二版 hisolate 用 Rust 静态分派把多键 LRU 秒数复用隔离在调用点。hpair 为 hiobs + hisolate，hfinal 另加 hgate。hcut 只用于估计观测成本，基于 hfinal 加诊断差异，禁止用作发行服务。labnormal 和 labnull 执行同一份完整逻辑，labnocounters 在命令计数和慢日志判定之前返回，labnoreport 跳过监控与统计报告，labnoprobe 连 Probe 计时也不启动。诊断进程只跑固定驱动，没有外部订阅者或控制操作。三种省略都不满足产品观测合同，不能视为优化方案、上线参数或严格物理下界。不同干预有重叠，不累加收益。
- Linux x86-64、AMD EPYC 9K65、64 核配额。Rust 1.100.0、默认 release、locked、thin LTO、1 CGU、debug=1。正式跑分无插桩。服务端绑逻辑 CPU 32/34/36/38，客户端 40–55，loopback。原生每个工作线程分别绑 32 起步的偶数 CPU。无 PMU 地址归属，无物理独占证明。cgroup 未限流无法排除外部干扰。

## 口径

每连接 256 个独立键，逐字节验证，64 B 命令以 16 连接 P16 为主。每批完整收发，P99 为整批延迟。完整预热后固定工作量，结束后另行逐键回读。TCP 结果文件记录服务 CPU ns/op、客户端 CPU ns/op、服务核数、P50/P95/P99/P99.9（ns）、RSS/PSS（KiB）、实际工作量、墙钟和 steal ticks。服务资源由进程 CPU 时钟与 smaps_rollup 读取。内存是窗口末的进程快照，非峰值或纯对象开销。启动、装载、最终验库与销毁均不计入稳态命令耗时。

panel2.py 使用固定种子，每两轮重新洗牌并反序执行，保留所有六轮。matrix2 为第一版 432 个窗口，long2 放大单连接和 4 KiB 请求量至 6 倍共 36 窗口，confirm2 对四项 P16 放大至 2 倍共 72 窗口。matrix3 用第二版确认。原生 embedded2、embedded3 读写真实 ByteStore API，每线程 2,097,152 次，64 次一批，P99 取各线程批 P99 最大值。byte 为默认关闭访问记录，lru 为实际启用。原生单独链接默认服务构建产出的库，不混用服务端 ELF。完整绝对数值和配对变化见 TABLES.md。运行 `python3 tables.py` 可重算；用 `python3 review.py results/matrix3.jsonl fresh hfinal` 可按指定对照重算。

## 第一版裁决

- 对父树，单独 hgate 的 SET、混合吞吐分别 −1.57%、−0.80%，各仅 1/6 有利。单独 hiobs 的 GET 吞吐 −1.24%，CPU −2.64%。不能拿静态符号缩小或组合结果给每一项单独授予资格。Probe::report 的符号大小从 9552 到 3842 字节，静态 call 数从 96 到 38，包含冷分支，不是每条请求减少 58 次调用。
- htick 单独使 MGET4 吞吐 +10.91%，CPU −10.36%，都 6/6。102400 条命令在单独插桩进程中从 627200 到 320000 次单调时钟调用。该组还避免了只要借用值时构建完整访问视图，不能把百分比全归给时钟。GET/MGET 实测无 glibc 堆分配，SET 两组均有 400 次 malloc、400 次 free。三格每 102400 条均约 6400 次 send、6400 次 recv。
- htotal 对 fresh 的第二组双倍窗口 GET、SET、MGET4、混合吞吐分别 +10.28%、+6.58%、+10.22%、+5.77%，各 6/6。长窗 4 KiB 对 foundation 吞吐 +3.60%，CPU −3.61%，批 P99 −2.74%。单连接短窗 +15.04%，长窗 −9.94%，同期 A/A 为 +12.92% 和 +7.04%。保留不利长窗，不推导稳定单连接收益。
- 原生 LRU 四键读在一、四线程吞吐分别 +43.52%、+37.26%。单线程 LRU SET 却 −2.49%、CPU +2.42%，各 6/6 不利。关闭访问记录时四线程 GET CPU +2.53%（6/6），SET 吞吐 −2.65%（5/6）。原来 0x295 字节的 Settings::touch 变成带临时秒数参数的 0x2f5 字节 touch_at。共享代码变了是事实，完整吞吐回退能否被此项单独解释，须看第二版。
- hlane 把 16 个独占写者和另 16 个溢出共享条带按需建立，RESETSTAT 在互斥区读偏移而不修改写者计数。真实代价包括新槽位管理、溢出 bank、重置后的常驻基准及读取时合并。MGET4 吞吐 −2.28%、CPU +1.17%，均 5/6 不利，未采用。原实验有 Rust 的 fetch_update 改名警告。未取得长期短生线程和预留空间资格。

## 证据解释

results 内 id2、receipt-h2、after2、verify3 记录构建与验证。wire2 是实际发行服务的正确性响应。logcheck、checklane 在最后的 ACK 后从另一条连接读统计。race.rs 以两轮 40 线程覆盖退出与槽位复用、并发清零、静止后精确计数；不证明任意并发历史的线性化。stamp.rs 检查 LRU/LRM/LFU、NO-TOUCH、长键、重复键、缺失和不同保护规模。另沿用 nested.rs 检查取消和异常退出。

clocks 文件的 calls 为单调、实时、其他时钟；events 依次为 malloc、calloc、realloc、非空 free、申请字节、send、recv、writev、epoll_wait。只采用计数，不采用注入后的时长。costs2 是 SIGPROF 抽样，保留 ELF 外的未归属样点；usage.rs:81 是取得表读锁，不能据其样点数断言统计记账或缓存一致性是根因。asm 文件是静态函数内指令统计。所有 profile 均与正式计时分开。

## 第四组，复制未启用时的公共记录

本组仅对照 hfinal 和它的单项差异 hrep。实际 release 树 acb649784db6ccf8244c1ce623b85bf9d1444ac5，应用于 f1b59373 加三项修改的复核树 5b4d42b8c1b9b9e80ced85360de2a7bbbb43a21f。hnull 是 hfinal 的符号链接。固定六轮随机顺序和反向顺序，七项 TCP 场景，吞吐、CPU、批延迟、内存测量同 matrix3。门槛在该组计时前记录在 results/gate4.txt，供 H 筛选单项，不是产品总体门槛。

- C 的 d7553f34 尝试对 plain native 命令省略外层收集器，保留其 HOLD 结论和 ARM P1、RESP3 SET 的不利结果。H 的 hrep 不看命令种类。仍在连接与执行引擎各查询一次复制状态，不缓存或跨越其中一个启用点，保留自定义 Engine 的 database 方法调用次序。只在本层未激活时不构造 Command。活跃时仍调用 begin_enabled(true) 并保留 Drop、恢复父上下文和执行错误。不能把两个不同处理的收益叠加。
- effect_asm.py 从真实二进制提取 ByteStore 的 step_with_session 与 execute_with_reply，两处原有调用都向 begin_enabled 传状态位。反汇编用于确认代码选择，不能据静态指令或栈帧宣称节省了多少周期。
- 原来四项 effects 测试保持不变先运行。effect_oracle.py 只在测试副本将活跃调用导入 capture，增加一次活跃、未活跃、再活跃的嵌套控制。在持有 CURRENT 可变借用时验证关闭分支不碰父状态，重新打开时另行查询。检查父所有者、子操作和 panic 后恢复。证据树不含该临时测试修改。
- effect_wire.py 对两版真实 ELF 运行同一复制客户端，在 Memory、Write-group、Sync-group 上各跑 RESP2/3。每组检查 14 个结果，包括各连接各自的 WAIT 目标、暂停、GETACK、发布及后台过期。初次驱动把整数回复期待为 Python int，实际 wire.py 返回十进制字符串。保留 effect-base.err 和初始行，修订驱动后重新跑全组，未改服务。帧收据仅记录操作名，不能证明逐字节复制完全相等。

## 第五组，严格逐键采样与独立复核

A 在 [7644304286](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7644304286) 提出的跨秒反例成立。tick_witness.py 只替换测试副本的访问秒源，读两个访问秒同为 123 的活键，第一调用返回 123，此后为 124。读完检查两个键的空闲秒，排序以去除桶位差别。f1b59373 是 [0,1]，只叠加 hisolate 是 [1,1]，只叠加 value5 恢复 [0,1]。三者原先的 h_atomic_access_metadata 都通过，说明这个测试不能覆盖跨秒。撤回 f555，不用近似的新定义替代既有行为。

|实测标签|树|相对 f1b59373 的变更|
|---|---|---|
|hsolo|af1d3b01eac457afeb6ff953b0a3941e9a8f5bab|只在两层复制效果记录未激活时跳过空构造，hrep 的单独移植|
|hclean|47838eb3dc9151f6a608a263e72c21d683b5f5ca|hsolo 加 hiobs|
|hstrict|0e26eba24df5146330ccff3a84b5b4b8e2afb5c0|hsolo 加 value5，只借值时保留逐键 observe，省去返回访问元数据视图的填充|
|prf1|b026b898a9700db7d98581e16accf351604a2741|A 的单项筛查对照，直接构建 PR 原树|
|alayout|b36bccfe420055f63987f1c45e7ef21b77363907|A 的 8655c235，独立替换 Active.database 的内部表示，未叠加 H 的任何改动|

matrix5 从头配对 main、foundation、ha5（同 ELF）、hsolo、hclean、hstrict，另在 layout5 单独比较 prf1、nullf1（同 ELF）、alayout。均使用前述基准。不要把不同窗口绝对数直接相除作为配对结果。独立分支推送同时含复验脚本和清单，与实测源码树的非产品差异另列。布局复核额外检查 database 的 None、0 和 u64::MAX 及取消、异常恢复和真实 TCP 查询。布局源码归 A，H 不合入。

复现依赖 18ac31ce 和 8655c235，如本地没有对象，先获取 research/pr158-session-h-chain-20261212 和 research/pr158-a-observation-layout-20261212 两条远程分支。脚本重建所有研究组，通常只需用 python3 tables.py 从原始记录复算。所有带测试时钟、诊断开关和临时 oracle 的树均与默认发布实测程序分离。
- 第五组第一轮 QA 的共享 CARGO_TARGET_DIR 误复用了 q5-exact 里的模拟时钟单元程序。hstrict 未含 H_TICK，测试输出却有 h_lru_crossing，且原访问时间测试读到 134 秒而非 10 秒。见 results/target-mismatch.txt。这一批 QA 判为无效，未进入计时，产品无修正。所有第五组产品 QA 改用每个源码独立 target，模拟时钟用例始终单独过滤。正式 release 从一开始即每个目录独立构建。第一至四组的历史证据按原执行身份保留，不将共享目标目录的通过记录扩展为最终候选资格。
- results/gate5.txt 在正式计时之前固定判定条件。主对照为四项 64 B 的 16 连接 P16。A/A 只估计本次波动，未作独立同分布或显著性保证。对新增表示/借用叶也检查 P99 和 PSS。A 的布局单独跑，无共同选择最快组合的事后重排。

## 第六组，跟踪票据及重新直接对照 PR

post5 目录下使用默认发布 ELF 和旧 sample.rs 单独采样，ledger6.py 按进程自己的 maps 和 llvm-symbolizer 的首个仓库内帧将每个样点只分给一个桶。results/post5.txt 为排名，results/ledger6.jsonl 为完整分类。SIGPROF 可能在系统调用返回时交付，libc 样点不等于其自身耗时。收集时没有其他基准并行，未用诊断耗时替代正式数值。以 PING 为例，hclean 2252 个样点中 111 个落在 client/tracking.rs，33 个落在第 389 行。含符号的默认二进制中按 Read::finish 追踪空状态，作为下面的控制起点。

单独的 102400 条 P16 控制见 clocks6.jsonl 和 events6.jsonl。GET、PING 在 main / prf1 / hclean 都是 6400 次 send、6400 次 recv、6400 次 epoll_wait，未计到 glibc 分配或释放。CLOCK_MONOTONIC 的调用次数如下。拦截器用系统调用转发时钟，只用于计数。

|命令|main|prf1|hclean|
|---|---:|---:|---:|
|PING|12800|217604|217600|
|GET|12800|320000|320002|
|四键 MGET|12800|627200|627200|

差量符合每命令两次计时和每个命中键一次访问时钟。计数包含服务循环及维护，不可按次数直接分摊 CPU 时间。普通路径无逐笔日志落盘的实证，主动移出统计会引入新的跨线程工作，且需要额外协议保证已应答命令的统计、慢日志立即可见。

- lone 直接基于 prf1 加 read6，树 c855e79a33c3afb43e2c5033d9f9828fd2cfdb3b。hread 基于 hclean 加 read6，树 24528f10f2ba4fadff14110bff55402c18d86f5d。该控制只内联资格检查和空状态结束判断，Pending 仍按 ticket 取消，Staged 仍正常释放。通过替换为 None 先解除登记再回调。独立测试目录的 read_cancel.rs 验证同客户端两个票据交叠、出错、异常退出和成功结束，未编进发行程序。
- 真实 tracking6.py 复用 PR 的 client_tracking.py，逐行对照同轮 prf1 返回值。结果仅保存行数、摘要及不一致索引。matrix6 使用六臂镜像顺序。null6 为 hclean 完全相同文件。先固定 gate6.txt，再测一次，不追加。通过 results/proof6.txt 核查实际执行身份。完整命令见 replay.sh 末段。

## 第七组，A 的整合树

[协调说明](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7645059071) 和 [生命周期测试](https://github.com/nazozero/nazo-state/actions/runs/48934461629)。没有把 O0 测试 ELF 用于计时。产品为 A 的 research/pr158-a-lifecycle-integration-20261212 分支 a7e2092a81bf037e620a57199e7b5548bf0eb1a3（af7），在 655 用 Git 差异恢复到索引，git write-tree 必须等于 7699717eef8f64fdcf05433f547844e15a84476a，未暂存差异必须为空。重现可直接从上述提交独立检出。稽核默认发行构建中 ExitWitness::exited 未被使用的警告已交 A，见 [评论](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7645102899)。原样构建，未抑制任何警告。脚本沿用前面已经构建的 main、prf1、hclean、驱动和运行方式，只新增末段。null7 和 hclean 同一 ELF。gate7.txt 在该树测量前固定。各自与 af7 的比较在本组内配对，不相加历史结果。

## 第八组，A 的单独命令时钟表示

ac8 对应 research/pr158-a-command-clock-20261212 分支 82c87a2a51c78733aeb5a6c7b14debfdd67259d0（树 017e912ee0368fdd91a52c9cea992774e418883e，父提交 f1b59373）。仅私有 State 改为三种可达状态。与 H 曾撤回的 LRU 跨键共享时刻没有关系。引用 [A 的同源时钟控制和两个八项收据](https://github.com/nazozero/nazo-state/tree/82c87a2a51c78733aeb5a6c7b14debfdd67259d0/research/pr158-session-a/command-clock-20261212)，未将其认作 H 自测。H 在正式发行二进制上另用 check8.py 检查 RESP2/3 活键的 MULTI/EXEC、二进制键、PTTL 合法范围、取消和已过期绝对期限。仅对照 prf1、同 ELF null8 和 ac8，五格六轮，未与其他变体叠加。gate8.txt 为计时前判据。两组均无插桩，均在上组结束后才启动下一组。复现需要获取以上两个 A 分支。CPU/op 和 PSS 均限服务进程。

## 第九组，单次 MGET4 复核

[已固定的判据](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7645471846) 见 results/gate9.txt。原先第七组的告警保留。与第八组无代码依赖。仅对第七组的两个实际程序延长单次窗口，大于 700 万条命令的每轮每臂两次，对照别名为 sameh9 和 samea9。每个进程都重新启动。每轮工作量相等，几何平均只用于消除指定别名作为唯一基准的影响。重算用 python3 screen9.py，原始每个进程的数据见 results/matrix9.jsonl。不把未触发阈值视作统计等价证明。无追加窗口。
