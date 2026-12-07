# 单连接 TCP 逐笔同步确认与恢复

Nazo 使用普通 Sync 服务。Redis 8.12.0、Valkey 9.2.1 均使用 AOF、`appendfsync always`、一个 I/O 线程，关闭周期快照和自动重写。这里只比较一个连接发出一笔 SET、收到成功应答后才发下一笔时的外部确认边界。两款参照产品在该配置下均在发送成功回复前完成覆盖该次写入的同步。[Redis 官方持久化文档](https://redis.io/docs/latest/operate/oss_and_stack/management/persistence/) · [Valkey 官方持久化文档](https://valkey.io/topics/persistence/)

新开的服务依次写 1,536 次，在 128 个固定二进制键上用同种子生成的新值覆盖。每一轮的各产品使用完全相同的内容。计时到最后一个成功应答为止，立即强杀进程，分别重开并按完整字节检查每个键的最后一次已确认值。共 36 次这样的启动、确认、终止及恢复试验，55,296 次 SET、4,608 个恢复键位全部通过。

| 值宽 | 实现 | 命令/秒 | 端到端 P99，微秒 | 服务 CPU，微秒/命令 | 进程 PSS，KiB |
|---|---|---:|---:|---:|---:|
| 64 B | Nazo | 1,207 | 4,362 | 48.8 | 820 |
| 64 B | Redis | 1,223 | 3,291 | 61.8 | 4,500 |
| 64 B | Valkey | 1,148 | 3,782 | 68.4 | 5,764 |
| 16 KiB | Nazo | 831 | 5,593 | 100.9 | 3,706 |
| 16 KiB | Redis | 846 | 5,398 | 117.2 | 5,979 |
| 16 KiB | Valkey | 827 | 5,444 | 133.5 | 8,490 |

表中每格为六个新进程的指标中位数。三种产品的六种排列各使用一次，两种宽度交替先后。server 与 client 分别固定在 CPU 5 和 6，所有目录位于同一 Linux ext4 设备；同一设备上同时运行其他核的长期检查。测试记录包含这种设备负载及共享主机波动。客户端使用 Python 和阻塞 TCP。CPU 由进程 utime + stime 的 10 ms 滴答得出，PSS 在客户端仍连接时读取；各轮 P99 由 1,536 个完整往返计算。该组单连接、小键集的实测仅覆盖所列使用方式。发布前同步边界参见 Nazo 的 `src/commit.rs`、`src/journal.rs` 及各参照产品该版本的 `src/server.c`（beforeSleep）、`src/aof.c`（flushAppendOnlyFile）、`src/networking.c`。Redis 来自上游 tag 8.12.0，提交 `215f2e33`，使用 libc 与 -O2 构建。ELF 摘要见 [identity.json](identity.json)。

第一次驱动在 Valkey 打开监听端口后立即请求读取，得到了合法的 LOADING 回复。这个未完成的试验保留在 [initial-incomplete.csv](initial-incomplete.csv)。正式驱动在开始计时和重开检查前均等到新连接能读取缺失的探针键，再从首个排列重新运行。表格只使用 [results.csv](results.csv) 的 36 个完整结果。

```sh
python3 compare.py REPO EXT4_SCRATCH OUTPUT NAZO_SERVER VALKEY_SERVER REDIS_SERVER --server-cpu 5 --client-cpu 6
```
