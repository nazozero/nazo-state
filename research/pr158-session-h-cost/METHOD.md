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
