# C4 系统调用、就绪与 CPU 采样诊断

本页仅复核已完成的 [CI 46287709266](https://github.com/nazozero/nazo-state/actions/runs/46287709266)，
固定源为 `64edb1cb2b4b1203873b284272819c745368bd77`。没有运行新实验。
**四份系统调用记录及两项就绪回归有效；三项 CPU profile 均为零样本，不能据此作热点归因。**

数据来自 artifact `15320674588`。独立重算 ZIP SHA-256 为
`cbbeb3d53d4b910f3598951789bc35bbae71fde4a64731bd483535ecdb90e64c`，
与下载记录中的 GitHub digest 一致。构建收据和 profile 元数据共同记录 ELF
`e65e1ac7360da122f5df0dd6cf90ec7e626e407728db7c7f861ded52d157f523`；
artifact 未包含 ELF 本体，本次没有独立重算其字节哈希。
31 份输入文件摘要、固定源校验、解析结果及范围见 [diagnostics.json](diagnostics.json)。

## 系统调用

四次诊断均为 `write`，64 个键、每值 64 B、1,024 次测量操作、零 warmup。
每次都完成全部操作，并在重开前后通过 64 个键的全部字节及基数核验。
下表保留 `strace -f -c -e trace=write,writev,fdatasync,fsync,futex` 的实际计数；
未出现的 `writev` 记为 0。原输入为 `strace-{engine}-{workers}.txt/.json`，
其哈希与逐行解析保存在 [诊断记录](diagnostics.json)。

| 引擎 | Workers | write | writev | 两者合计 | fdatasync | fsync | futex | futex 错误返回 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| baseline | 1 | 2,190 | 0 | 2,190 | 1,088 | 13 | 11 | 0 |
| candidate | 1 | 14 | 1,088 | 1,102 | 1,088 | 13 | 11 | 0 |
| baseline | 4 | 2,192 | 0 | 2,192 | 542 | 13 | 2,571 | 2 |
| candidate | 4 | 16 | 530 | 546 | 530 | 13 | 2,431 | 0 |

单 worker 中，候选的 `write + writev` 合计下降 **49.68%**，`fdatasync` 数相同；
这与既有 header/payload 从两次普通写合成一次向量写的机制一致。
四 worker 中合计下降 **75.09%**，与聚集已就绪 frame 的机制一致。
上述机制关联属于结合源码的解释，计数本身覆盖整个进程：包含初始化、恢复及输出，
没有按 WAL 文件描述符过滤，不能将其直接当作纯 WAL 调用数或吞吐加速比。

四 worker 的 `fdatasync` 为 542 与 530；并发调度及跟踪开销会改变既有组提交的分组，
该差异不能解释为降低同步策略。四次的 `write/writev/fdatasync/fsync` 均无错误返回。
baseline 四 worker 的两个 `futex` 错误返回没有保留 errno，无法仅凭摘要定性；
该次 benchmark 的操作错误数仍为 0，完整状态核验通过。
`strace` 的时间百分比只是被选择系统调用的跟踪时间占比，不能解释为 CPU 热点或
未跟踪程序的总 wall time 占比。这四次诊断不加入主性能矩阵。

## Redis / Valkey 恢复就绪

两次独立回归均为 4 workers、256 个键、每值 4,096 B、8,192 次 `write`，
每 worker 2,048 次，零 warmup。原输入为 `loading-redis.json` 和
`loading-valkey.json`，字段与哈希见 [诊断记录](diagnostics.json)。

| 引擎 | recovery.loading_polls | 完成操作 | 操作错误 | 重启前 / 后核验键数 | 全部字节和基数 |
|---|---:|---:|---:|---:|---|
| Redis 8.12.0 | 2 | 8,192 | 0 | 256 / 256 | 均通过 |
| Valkey 9.2.1 | 2 | 8,192 | 0 | 256 / 256 | 均通过 |

两项均实际经过 `LOADING` 重试，随后收到 `PONG` 才进行恢复核验，覆盖了此前仅凭
`INFO` 身份匹配便提前返回的缺陷。两项均确认删除本次数据目录。
恢复过程为成功确认后的 `SIGKILL` 再启动，不是物理断电测试；这两次短回归不用于
正式吞吐或尾延迟结论。

## CPU profile：本轮不可用

原始 `profiles/status.json` 为 `incomplete`，三个案例均原样保留如下结果：

| 引擎 | 原始 status | record / decode / report 退出码 | samples | 有效报告 |
|---|---|---|---:|---|
| baseline | record_or_workload_failed | 255 / 255 / 255 | 0 | 无 |
| candidate | record_or_workload_failed | 255 / 255 / 255 | 0 | 无 |
| Kevy | record_or_workload_failed | 255 / 255 / 255 | 0 | 无 |

三份 `record.stderr` 均报告 perf 事件访问受限、`perf_event_paranoid setting is 4`，
以及无法打开任何记录事件；随后 decode/report 均报告数据文件为空。报告文本为空，
profile 工作负载的核验结果也未取得。完整状态、命令及错误文件摘要见
[诊断记录](diagnostics.json)。

本轮脚本的权限错误识别条件没有匹配这版 perf 的错误措辞，因而未进入已配置的可选
sudo 重试分支，三个案例的 `privilege` 均为 `user`。这里保留原始状态和缺失证据，
不把成功的可选诊断 workflow 步骤等同于采样成功。

原计划为 `cpu-clock:u`、999 Hz、平面用户态 on-CPU 采样，4 workers、每值 4,096 B、
20,000 次写及 256 次 warmup，范围包含整个命令的初始化、warmup、测量和恢复。
即使采样成功，该方法也不能分解内核时间或离开 CPU 等待同步的耗时。
本轮实际为零样本，无法对序列化、复制、CRC、分配或锁成本报告热点百分比。
任何后续采样结果应保留独立运行与来源，不能覆盖这三份 C4 失败记录。
