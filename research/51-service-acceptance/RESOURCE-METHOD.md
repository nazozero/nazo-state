# U51 服务资源复验方法

固定候选为 49d1cd59afd024985e770cdaa101c49a762d3615。运行命令从归档解包后的工作区根目录执行，候选可执行文件路径和四个 guest CPU 按现场填写。脚本通过 `--study-dir` 使用该提交的 `research/75-service/round77/study.py` 与上一级的 `server_harness.py`。

```sh
python3 -B u51-evidence/measure_resources.py --candidate /path/to/nazo-service-research --study-dir /path/to/research/75-service/round77 --cores 1,2,3,4 --output resource.jsonl
```

## 固定工况

Memory 服务上固定两键，共 524,352 B 值。预热后先独立测正常 GET，再运行两次相同的“集中请求、暂停读取、正常 GET 并发、完整读回、关闭慢连接、正常 GET”周期。每周期八个慢读连接各发送十六个 512 KiB GET，客户端请求 SO_RCVBUF=8192，分别校验全部回复共 64 MiB。冷值只保存一次。服务端在真实内核背压下填充输出缓冲区。正常探针使用固定候选附带的开放到达生成器，计划 2,000/s、2 s；保留准时完成、排空、拒绝、生成延迟、发出至用户态收包、端到端分布。每阶段 4,000 个正常探针样本，P99.9 不作验收。

每轮对比相同活跃 KV 集合下的资源与探针，并在最后删除两键、关闭全部客户端、以同一服务进程观察回收。服务端退出前等待 TCP 残留最长 75 s；超时记录未回收数量。退出回收使用 wait4 记录服务、慢读与探针进程的全生命 user/system CPU、最大 RSS、缺页、上下文切换。三进程 CPU 含核心、系统调用及被计入调用线程的网络栈开销；观察者含启动探活与编排成本单列。workload 的 PID 样本保留 /proc/stat 的 user/system tick、RSS/PSS、FD 和磁盘读写计数。进程与连接数皆固定。这个有限数据集不能证明任意 KV 数据集的总内存硬限额。

## Linux 资源口径

| 指标 | 来自哪里 | 如何解释 |
|---|---|---|
| RSS/PSS | 两客户端及服务的 smaps_rollup，wait4 给各进程 maxrss | 进程驻留与共享内存摊分，跨进程峰值不保证同时发生 |
| TCP RX/TX queue | /proc/net/tcp 和 tcp6，按服务端口双端分类 | 字节与 TCP 状态，监听队列不计为 payload，TIME_WAIT 显式保留 |
| SO_MEMINFO | 按 PID 用 pidfd_getfd 只读复制本端 socket FD，按 inode 去重并验证，调用 getsockopt 后立即关闭 | 实际 rmem_alloc、wmem_alloc、wmem_queued、fwd_alloc、optmem、backlog、drops 与配置缓冲上限分别保留。多项可重叠，禁止相加后再与队列字节或 RSS 相加 |
| 残留及全局成本 | 关闭后端口级 TCP 状态，/proc/net/sockstat，guest CPU 的 system、IRQ、softirq、steal 等计数 | 没有应用 FD 的连接仍可被端口状态观察；全局 TCP 页、内核 slab、后台软中断与 guest steal 无法可靠逐请求分摊 |
| 采样开销 | 每个样本开始/结束单调时间以及观察进程 CPU | 各 PID 及两端并非硬件原子快照；观察者与服务、客户端分核，采样峰值是离散观测 |

同 UID 兄弟进程的 pidfd_getfd 及 SO_MEMINFO 在本环境实测可用。独立健康性夹具在本机普通 TCP 上发送 2,048 B，采到 RX queue=2,048 B、rmem_alloc=2,880 B、fwd_alloc=1,216 B，属采样器自检。ss 的 INET_DIAG netlink 在此返回 EPERM，因此采用逐 socket UAPI。新 shell 和被测程序要在同一次 exec 启动，以共享 PID 和网络 namespace。

环境报告 AMD EPYC 9V74、hypervisor、Linux 6.18.64、guest CPU 0–8，未暴露 cgroup 控制文件、PSI 或可核实的物理核独占信息。报告的 MemTotal 为 10,206,448 KiB，无 swap，工作区为 /dev/vdb ext4，/tmp 为 tmpfs。当次空闲空间和内存随其他任务变化。磁盘模型、后端隔离、设备队列与掉电保证不在本次可核实范围。socket 实际内存分项与进程 PSS 可据实报告；无法认证所有内核资源和虚拟机成本的单一总量。两轮资源恢复亦不能证明小时级稳定；小时合同单独验收。
