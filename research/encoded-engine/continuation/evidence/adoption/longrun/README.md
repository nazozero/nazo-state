# 同一进程的混合负载、期限与强制终止后恢复

Memory、Write、Sync 同时在一台 Linux 主机上持续运行，每种模式各用一个服务进程和一个已连接客户端，总观察窗口为 30 分钟。客户端和被测服务继承各自的 CPU 亲和性，Memory 与 Write 使用 CPU 7，Sync 使用 CPU 8。持久目录位于 ext4。运行时和此前独立重构得到的 Nazo 服务 ELF 一致。每个运行使用独立 PID 命名空间，跨文件的 PID 数字可能相同。此处着眼于服务寿命、确认状态与资源随时间的变化，交错执行的三组不作吞吐排名。

每一轮执行 1,088 条混合数据操作，包括读、覆盖、条件写、删除、取走、永久化、到期和含重复键的多键操作。随机键属于固定的 1,024 个二进制键，值宽跨 0 至 16 KiB。每轮另用 MGET 核对全部键的值，再用 PTTL 核对全部键的期限类别。一个独立的 5 ms 短期键在下一轮必须自然消失。两种持久化模式每八轮执行一次 NZSYNC 与 NZCHECKPOINT，随后继续写入。同一个进程一直运行到最后一轮，完成在线核对后发送 SIGKILL，Write、Sync 均以新进程重新打开相同目录再按模型核对。Memory 按其易失合同完成在线核对。计时命令计数只包含每轮的 1,088 条数据操作，模型检查、短期键和维护命令另计。

进程 PSS、RSS 高水位、FD 数、线程数，以及目录内文件逻辑长度之和，在每轮校验后采样。目录采样包含当时的 checkpoint 与后续日志字节，采样点之间的瞬时磁盘峰值可能更高。PSS 为用户进程映射，不含内核 socket 和页缓存；RSS 高水位为内核报告的 VmHWM。四个时段按每种模式实际经过的墙钟时间等分，统计每段样本的中位数。观测时长、键数、操作分布和 checkpoint 周期共同限定结果的适用范围。

原程序 [continuous.py](continuous.py) 接受仓库、ELF、ext4 临时目录、输出目录和模式。默认 1,800 秒、每轮最短 0.5 秒；校验耗时更长时不会缩减工作。同机同时启动三条命令，然后运行 `python3 summarize.py OUTPUT` 即可从三份 JSON 和三个 CSV 复算汇总。

```sh
taskset -c 7 python3 continuous.py REPO SERVER EXT4 OUTPUT memory &
taskset -c 7 python3 continuous.py REPO SERVER EXT4 OUTPUT write &
taskset -c 8 python3 continuous.py REPO SERVER EXT4 OUTPUT sync &
wait
python3 summarize.py OUTPUT
```

## 连续运行的结果

每种模式的单进程都运行超过 1,800 秒。合计 11,694,912 条混合数据命令、10,746 次短期键自然到期检查和 894 次持久化检查点。三组逐轮全键核对均通过。Write 和 Sync 最终 SIGKILL 后的独立进程均恢复了最后一个检查点以后的已确认修改，并通过相同的全键值与期限检查。

| 模式 | 实际秒数 | 混合命令 | 四个连续时段的 PSS 中位数，KiB | 采样 PSS 最小–最大，KiB | RSS 高水位，KiB | FD / 线程 |
|---|---:|---:|---|---|---:|---|
| Memory | 1,800.25 | 3,915,712 | 2,056 / 2,012 / 1,979 / 1,963 | 1,192–2,294 | 3,692 | 6 / 1 |
| Write | 1,800.30 | 3,915,712 | 3,255 / 3,435 / 3,501 / 3,504 | 1,281–3,611 | 5,492 | 9 / 1 |
| Sync | 1,800.02 | 3,863,488 | 3,741 / 4,107 / 4,241 / 4,264 | 1,410–4,280 | 6,184 | 9 / 1 |

[机器可读汇总](summary.json) · [Memory 全样本](memory.csv) · [Write 全样本](write.csv) · [Sync 全样本](sync.csv)
