# H · #158 默认发行构建的实际成本

研究分支 research/pr158-session-h-chain-20261212。仅供 A 独立选择与集成。此处的 H 是同一执行者的源码与性能复核，未授予独立人员签署或生产合并许可。

## 复现

在完整获取本分支的 Linux x86-64 仓库外创建空目录，执行 `bash /path/to/research/pr158-session-h/replay.sh`。可设 H_CONTROLS=1 重建早期消融。需要 Rust 1.100、Python 3.10+、llvm-symbolizer 与对应逻辑 CPU。源码在目标机 git clone 并检出，独立 target，默认 release，未用 CI 的 128 CGU 覆盖。测试专用动态库只在诊断单独进程加载，正式组无注入。默认 Memory，TCP loopback，服务用 32,34,36,38，客户用 40–55，连接上限 128。容器 KVM，逻辑 CPU 预算 64，可见 SMT 拓扑，不能推定物理独占。两个 perf_event_open 请求（硬件、软件）均 EPERM。

- 生产 main 6b95449d493b72690265a5ec23ec0c7dcad1bf8e，起测 PR a0979111a021489014550549fb1177ed83d55637。实验中 PR 快进到 320c490e56b1dcd6e3acc495cada24bfa1208755。新增 FULLRESYNC 围栏，不混算前后样本。
- 5b9f46e 单列 A 的 451ca27d tracking 资格判断。8e31620 复用已有客户端短命令标识，比较完整字节及长度，不缓存权限、键或命令结果，长名与子命令继续走原逻辑。79a98d4 分离未启用的嵌套计时退出和低频慢日志物化，仍对每条外层命令计时与统计。338969e 仅在未配置访问记录时省去变更前的无效查找。四次提交可分离，存储与 TCP 不以相加方式估计。
- 第一期 track/note/diag/combo/chain 均从 a0979111 构建。track 单独带 A，note/diag 分别再加 H 的命令或诊断，combo 合两项，chain 再加实验性桶位复用。controls.json 保存未格式化的早期实测差异和弃用对照。早期 ELF 不等同于后续格式化和更新父提交后的构建。无须重建组合即可查原始数据。
- 新树 latest 为 320c490e，honly 仅 H 的两项服务改动，joined 为 79a98d4，slim 在 joined 上用 Option 省去关闭追踪时的作用域构造，stack 为 338969e，包含存储短路、不含 slim。六臂包括 main，六轮循环位置均衡，格内相同工作量。多臂轮转不等于完全消除一阶残留或宿主噪声。

## 测量口径和原始记录

- results 内为逐进程记录。在此目录运行 `python3 summary.py results/final.jsonl` 看绝对中位数，`python3 compare.py results/final.jsonl pr combo qps cpu p99 pss` 看轮内配对、正向次数及逐轮绝对值。配对变化取 median(B_i/A_i − 1)，和绝对中位数之比可能方向相反。每行记录所有实际完成命令，绝不把 MGET 的四个键计成四次。单进程一格，失败即停，结果不删轮次。
- TCP 使用 RESP2 固定二进制值和确定性键序，每连接 256 个私有键，变值 SET，每五条一次写形成 80/20，MGET 每次四键，预热四周期。所有响应逐字节核验，完成后读回全部键。qps 为完整闭环含逐批校验，cpu/cli 为服务/驱动进程 CPU ns/命令，p50/95/99/999 为整批 write_all 至 read_exact 的纳秒，不能除以流水深度当成逐条延迟。pss/rss/anon/file 为服务结束窗口 KiB，进程级快照，不是纯引擎或峰值。预热、建连和读回不在稳态计时内。无开放到达或持久化性能外推。
- base 是初筛。leaves 逐项消融。aa 使用同一 pr ELF 硬链接。final 是独立加倍窗口。width 是 1/4 连接 P16。A/A 中 1 连接 P1 吞吐配对中位 −21.75%，MGET4 −5.76%，不可用小幅排序证明优劣。16 连接主面板服务 CPU 接近四核，驱动另算。
- native.rs 直接链接相应库，ByteStore 与 Native 均为共享内存实例，1/4 调用者，每人 2097152 次，均执行最终校验。p99max64 是最慢调用者的 64 次一组耗时 P99。lookup 比较独立相同功能库 raw 和仅去冗余查找 lazy。core 使用实际服务构建的核心库，chain 携带更激进复用。native-aa 同 ELF。pinned 对 pr/lazy/chain 在预热后分别绑核，用于分离调度敏感性。未用编译期间的探索性筛查作为采用依据。
- diagnostic、prof-combo、symbols 和 clocks 仅诊断。SIGPROF 以 997 μs CPU 间隔抽样，每个 PC 取首个可识别的项目源码帧，保留未解析部分。采样不代表逐函数精确耗时或硬件原因。clocks 把 clock_gettime 改道 syscall，仅以共享映射计数，三列依次为 monotonic、realtime、其余。不能将插桩耗时当作正常时钟成本。receipt 含 ELF、锁、编译器、测试摘要。最初 receipt.sh 输出完毕后因尾行 CR 报错，已去掉 CR，未重跑测量。
- 服务 wirecheck 直接执行真实默认 ELF，检查动态慢日志、命令统计、错误、EXEC、RESP3 OPTIN 失效与 MONITOR。正确性测试另用 debug0，和 release 计量分开。

## 第一期结果与反例

a0979111 对 main 的六轮长窗结果见 final。64 B P16，16 连接 GET 990.35→513.69 万次/s，SET 958.31→424.66，MGET4 629.44→344.87，混合 985.21→479.34。PING 同样 1226.31→535.46 万次/s，说明存在公共开销，不能全归因到存储。GET 的 PSS 中位从 3050.5 到 10171.5 KiB，其中匿名 968→1850，文件页 2090.5→8295.5。分项中位不一定相加等于总中位。ELF 的 .text 2264902→30642053 字节，不能把整个文件尺寸算作 RSS。

1. 客户端未启用追踪也会 Weak::upgrade。PR GET 在 tracking.rs:1276 采到 192 个点，0x2007e64 为 lock cmpxchg 后继位置。单独加 A 后 GET 配对 −1.82% 而 SET、MGET、混合 +6.00%、+4.87%、+8.15%。证据不足以宣称单项普遍提升。
2. combo 对 pr 长窗 GET、SET、MGET4、混合配对吞吐 +8.28%、+10.75%、+4.72%、+10.47%，CPU/op −7.27%、−10.08%、−8.67%、−9.90%。MGET 幅度未超 A/A 吞吐波动。4 KiB GET P64 批 P99 绝对中位 436.62→445.29 μs，配对中位 −2.78%，保留两种结果。两项改动均未去掉默认观测或访问时间维护。每 102400 条 P16，main 单调时钟调用 12800，PR PING/miss 217600，GET 320000，SET 422400，MGET4 627200，混合 340480。额外次数与诊断起止及活动访问记录相符，不能把时间差全归因到时钟。
3. 未配置访问元数据时，构造 capture_access 入参仍执行 Table::find（native-pr 的 0x31330c，0x31331c 进入 capture_access）。lazy 在原组合之外的独立查找消融 SET 单/四调用者 +15.10%/+9.21%，GET 四调用者 −11.15%（CPU −0.63%，尾部 −9.85%），绑核复核 SET +21.93%/+11.48%，GET +4.16%/+1.13%。更激进 chain 屏蔽了部分查找但 core 四调用者 SET −8.49%，绑核后 +0.32% 且 CPU +4.89%，TCP SET 对 combo −4.58%。拒绝将复用旧桶位逻辑并入交付。
4. 这是分段工程证据。未清除相对 main 的整体回退，未证实 PSS 全面改善，不能把 P1 波动、A/A 同量级变化、其他会话的结果或不同 ELF 的数字算作通过。
