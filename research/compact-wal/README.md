# #146 紧凑 WAL 与 Checkpoint

基线是合入 #145 的 `7a78b49c`。嵌入式使用 `with_compact_wal()`，TCP 使用 `--compact-wal`。默认写完整后像。已确认前缀、同步、状态发布时间和降级步骤见[持久化合同](../../docs/RELIABILITY.md#compact-wal)。

## 可复核的结果

同一个 release 程序切换 WAL 表示。Linux 上的数值取四轮各自中位数。TCP 单连接、流水深度 16、16 KiB 值，每轮每臂 2,048 条有效期限修改，交替执行 PEXPIREAT 和 PERSIST。P99 以整批请求往返计。

| 场景 | 完整后像 | 紧凑 WAL |
| --- | ---: | ---: |
| TCP 每次期限修改的 WAL | 16,421.34 B | 35.34 B |
| Write-group 吞吐 / 批 P99 / 服务端 CPU | 118,571 次/s / 196 µs / 6.99 µs 每次 | 337,034 次/s / 84 µs / 1.41 µs 每次 |
| Sync-group 吞吐 / 批 P99 / 服务端 CPU | 12,214 次/s / 4,565 µs / 10.42 µs 每次 | 43,866 次/s / 491 µs / 2.81 µs 每次 |
| 嵌入式 Write，修改 512 KiB 永久值的 8 B 字段 | 524,324 B，线程 CPU 127.35 µs | 44 B，线程 CPU 1.38 µs |
| 同样大小的固定时钟有限期限字段 | 524,334 B | 54 B |

写入方区分可单遍恢复的缩期和会复活前值的续期。普通 WAL 重开遇到仍需找回的值时顺序重扫同一锁定文件。值长见证在 128 个 512 KiB 旧值被替换为 1 B 的样本中把重开峰值从 68,616 降至 2,520 KiB。该日志重开 46.10 ms，完整后像对照 36.23 ms。对于小值，若完整后像额外占用的字节数不超过键与恢复条目的大小，写者保留完整值。131,072 个 32 B 值续期后删至一个，门槛将重开峰值从 33,146 降至 13,504 KiB，重开从 158.24 降至 88.32 ms，前台续期从 63.15 增至 91.31 ms。extent 上任意续期仍用后像。

固定时钟的四次重叠 Checkpoint 在普通和 extent 上均从四份快照降至一份，约 64 MiB 降至 16 MiB。等待者拿到锁后复核最早期限。跨期、同步故障和过晚到达均有独立对照。TCP Sync 四对均从两次根文件同步降至一次；普通 Write 在暂停点只接纳了一个调用，两版均需两次。首次快照发布前仍阻塞写者。

共享十进制计数器的直接进位在两组 CPU 上出现反向结果；百万键随机多读的位排名索引同时增加 CPU 与 P99；将接收缓冲转为大值所有权使后续 DEL/GETDEL 的完整换入换出周期产生更多缺页。缩短帧头减少了短帧字节，但 216 个窗口没有给出一致的端到端收益。这些试验均保留原实现。64 B 行的字段修改也有代价，本轮 Write 的每次 CPU 从 1.45 增至 1.67 µs。

## 复现

生产源对应 `1d0cd263`。历史提交保留单次试验驱动、逐窗数据、已拒路线与两个独立恢复对照。四客户端 KiviDB 1.2.2 的同机对照见 `hosted-peers.csv`。每个客户端 18 批，每批 16 命令，单窗口 72 批，报告的 P99 是该窗口最大批耗时。Kivi 的 AOF always/everysec 与 Nazo 的 Sync/Write 各自按原确认合同解释。[驱动和逐窗数据](https://github.com/nazozero/nazo-state/tree/0227d12ec0fb188ddff28ff9041e8144fbb46636/research/compact-wal) · [构建与复现细节](https://github.com/nazozero/nazo-state/blob/0227d12ec0fb188ddff28ff9041e8144fbb46636/research/compact-wal/REPRODUCE.md) · [Linux 六组试验与 macOS 重开](https://github.com/nazozero/nazo-state/actions/runs/47990252238)

```sh
cargo test --locked --workspace --all-features
python3 research/compact-wal/cross_open.py /absolute/path/to/server-145 /absolute/path/to/server-146
```
