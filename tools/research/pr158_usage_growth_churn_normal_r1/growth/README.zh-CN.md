# 固定工作量 GROW / CHURN：共享实验源码

这是独立、尚未编译或运行的实验源码。生产源码、原五个 driver、原正常 O3 helper 和
原 378 项面板均未修改。实际编译、产品执行、性能样本数均为 0。

## 源码与复用边界

`driver.rs` 是一个只支持新 Memory Native 与 loopback TCP 的固定工作量 driver；
`run_cell.py` 只运行一个被外层监管的 cell，没有另建多角色面板或通用 benchmark 框架。
三 block、p0/c0/p1 轮换及逐块双亲本/A/A比较仍由主控按原计划安排。

`original_blocks.rs` 逐字复用原 driver 的 Latencies、barrier、setting、x/y/val、bulk 与 key。
原 driver SHA 为 `3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6`。
TCP adapter 的 socket 设置、write_all、read_exact 与完整预期回复比较，除新 measure 的
参数外保持原正文。Native 使用同样公开的 Native::set/get/del；无内部 Table、Footprint、
capacity 或 memory_usage 读取。新增操作仅是任意键 DEL 必须返回 1，以及 GET 必须为空。

单 cell 观察器复用原 `run.py` 的 server context 和 selector result reader，原文件 SHA 为
`47353f98fddb3335b6b968111ab6a198772384f19a33133f3782be4b2b3a8820`。
Linux process CPU clock 表达式相同。内存数据改为读取并保留同一份 status/rollup/smaps，
保证报告值对应实际留存正文。外层 `owned.py` 与已实际通过的 Usage ordinary helper
逐字相同，SHA 为 `9da2226f74ce8655f21e0bc9ecf876a51de584ff4523337d04ce69b66dc83e0d`。

## 工作量与公开状态断言

正常实验固定 N=1,000,000，16 命令一批，值为原 `val(id)` 的 32B x/y 周期，键为原
`key(id)`；OWNER 为空、KEY_BYTES=8、VALUE_BYTES=32。键 ID 最大不足四百万，因此
原十进制键仍为 8 字节。不使用内部 hash、bank 宽度、容量阈值或布局信息挑选键。

| 场景 | 阶段 | 命令数 | 断言 |
|---|---|---:|---|
| GROW | grow | N SET | 每个唯一键写入成功；从新空 store/server 开始 |
| GROW | verify_final | N GET | 每个键的精确 `val(id)` |
| CHURN | prepare | N SET | 完整建库成功，成本单独保留 |
| CHURN | verify_prepared | N GET | 建库结果按同一 GROW 合同验证；成本单独保留 |
| CHURN | churn | 6N | 三个 epoch，每步先 DEL 一个存在键，再 SET 一个从未使用的新键 |
| CHURN | verify_final | 4N GET | 前 3N 个已删 ID 为空，最后 N 个存活 ID 值精确 |

CHURN 的完整操作数为 12N，只有其中 churn 的 6N 是该阶段吞吐分母；其余阶段没有消失。
每批 CHURN 是八个 DEL→SET 对，所有批次都恰好 16 命令，没有隐藏 reset/purge/reclaim。
存活数在 N−1/N 之间，删除与插入顺序两臂完全相同。

epoch e 的第 i 个旧键是 `e*N + ((65537*i + 104729*e) % N)`，新键是
`(e+1)*N+i`。这里是公开输入 ID 的仿射置换，不读取生产哈希。源码要求
`gcd(65537,N)=1`；既定百万键满足这一条件。每阶段记录顺序敏感的 u64 logical-event
fingerprint，明确它不是密码学摘要；输入正文由冻结源码、N 与原 key/val 唯一确定。

准备阶段额外显式保留 `verify_prepared`，是把“按 GROW 合同准备”的验证成本列明，
不是计入 churn 吞吐或省略成本。最终正确性只依赖公开回复与全域 GET，不拿候选缓存
来证明候选缓存。没有新增异常、故障注入或 mutant。

## 有界生成与计量

任何时候只有一个可复用 Batch，最多 16 个操作及其键、请求和预期回复；不预建百万
Vec<Batch>。一份原始 65,536-bin 直方图在构造阶段分配并触达，随后复用。生产循环中
请求生成、键分配、fingerprint、完整调用及回复断言都计入该阶段 wall。最后一个 batch
的 key drop 也在阶段结束前完成。

批次直方图只测 `run(batch)` 到完整回复验证结束，保持原 nearest-rank 上界编码。
报告 `batch_p50_us`、`batch_p99_us`、从同一原始 histogram 推导的 `batch_p999_us`、
精确最大调用时间及调用时间总和。**不把 batch P99 除以 16 当作单命令尾延迟。**
完整阶段 QPS 才使用包括生成成本的 wall。reset histogram、记录 JSON 和写 histogram
属于观察器/实验 bookkeeping，在进程生命周期计量中保留，不混称产品执行时间。

协议采用一行输出对应一次 acknowledgement：before_construct、constructed、构造结果、
每阶段 ready、measured、阶段结果，以及 complete。阶段结果也等待 acknowledgement，
避免原 selector reader 遇到 TextIO 已读入第二行但 OS fd 没有新数据的阻塞问题。

Native 的 `cpu_ns` 包含 driver，单位仍为每条声明命令的 ns。TCP 的 `cpu_ns` 是 service
CPU/命令，同时保留 client 与二者之和；不直接比较两表面的绝对 CPU 值。两进程在每个
blocked barrier 留存 RSS、PSS、VmHWM、Anonymous、file-mapping RSS，以及完整原始
status/smaps_rollup/smaps。file-mapping RSS 与 Anonymous 可因私有 COW 重叠，不当作
可相加的互斥分类。

这里的 CPU 差量来自 ready 与 measured 两个边界快照，覆盖完整阶段生成和回复验证；
service 在 driver 等待边界采样、记账时仍可能消耗后台 CPU，因此不称纯调用 CPU。
`received_ns` 在 Python 文本 reader 取得整行后立即记录，早于 stdout 留存、JSON 解析、
checkpoint 和 smaps 压缩；它不是内核 pipe 的抵达时间。冷启动和
`observer_release_to_barrier_ns` 使用该接收事件锚点，不包含接收后的观察器落盘时间。

冷成本包括 driver spawn→首屏障、Native store 或 TCP connection 与 histogram 构造；
TCP server startup 单独保留 CPU、wall、内存。另保留 RUSAGE_CHILDREN 原始值与可加的
CPU 差量，覆盖准备、验证、记录输出和 Native 析构/进程退出。ru_maxrss 是最大值，
没有按差量误算。`observer_cpu_ns` 单独记录 worker 入口到 finally 中末次计量的 CPU，
不含 main 输入验证、外层 supervisor 和末次 checkpoint，不称整个 cell 的观察器 CPU。
完整产品生命周期 CPU 仍由回收后的 RUSAGE_CHILDREN 差量保留。

## 所有权与失效样本

每 cell 创建全新 output、Memory server 工作目录与 histogram 目录。只连接该次原 server
context 返回的 loopback 端口。所有产品子进程都留在一个既有 owned 进程组内；外层有
完整总 deadline，结束后要求 wait/quiescence。失败 stderr/stdout、已完成阶段与部分状态
都保留，不删除现有输入或伪造补全。

正常 driver 必须退出 0，所有 exact 状态与 histogram/count 必须闭合。原 server context
在 finally 中 wait，但只暴露 pid/port，没有暴露 returncode；此处不合成一个 server exit 0。
它的 finally 返回与外层实际整个进程组 quiescence 才是回收证据。

## 编译与执行仍缺少的证据

当前只有 Rust 1.100 rustfmt 解析/格式与 Python AST、源码复用和协议静态核对。没有 Rust
typecheck、link、preflight 或真实产品实验。额外 driver 必须在 **同一正常全功能 O3 closure**
仍存在时链接，原 release flags 不变，编译前后核对原所有 rlib/so 身份；此前 12 ELF 归档
没有保留这些中间库，不能拿旧归档假装已经具备新 driver。

`link-contract.json` 给出两条额外链接的合同，尚未绑定实际 compiler invocation/ELF。
`cell-plan.template.json` 故意不是可执行计划，build review 为 false、二进制 pins 为空。
只有完成真实 normal builder 与独立实际 link 审计后，主控才能冻结有效 cell plan。runner
验证这些外部证据文件的 hash，不代替上游真实构建审计。

先计划普通小规模 N=80 preflight：五个完整 16 命令批次、非恒等仿射置换及三 epoch，
仍用同一源码/路径，不计性能结论。真实时长与资源上限由 preflight 记录确定，当前不
承诺完成秒数。随后才按原计划执行 36 个 GROW/CHURN 窗与独立 54 个百万驻留窗。

Usage 普通 Native 收益与单 TCP hash50、TCP4 mixed50 的已测负项继续保留；这个实验
不能替它们解释原因或替代完整性能与正确性复核。
