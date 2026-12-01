# 同 TCP 部署的开放负载对照

三种服务各用一个 Linux 服务核，其余三个逻辑核在同一 allowlist 内运行真实生产者、四个连接 worker 和观察器。每进程测六秒，负载为 8,192 个二进制键、64 B 可辨识值、约 80% GET 和 20% 改值 SET。生产者按绝对时间发出计划，所有回复和最终全键状态均经校验。Sync 对照使用逐请求成功的共同合同，Redis 与 Valkey 配置回读 AOF always，三个服务每个 Sync 进程均在正常重开后核对完整数据。正式构建、命令、有效配置、独立 CPU、每 250 ms 的 RSS/PSS、完整 HDR、计划数和排空数在原始 zip 中。

## 固定工作量的五轮配对

比值分子是 Nazo，分母分别是 Redis 8.12.0、Valkey 9.2.1。先配对每一重复，再取中位。生产者忙等成本始终计入总 CPU。表内的 CPU 比值按全部成功操作统计；延迟是读角色从计划到完整回复的分布。五次都无拒绝才在该速率列比较成本。原始数据还记录了从计划到生产者提交、客户端 FIFO、编码和 TCP 请求墙钟的独立分布。

| 部署 / 计划每秒 | 服务 CPU/op 比，Redis / Valkey | 总 CPU/op 比，Redis / Valkey | 读 E2E P99 比，Redis / Valkey | 读 E2E P99.9 比，Redis / Valkey |
|---|---:|---:|---:|---:|
| memory / 20,000 | 0.843 / 0.857 | 0.972 / 0.975 | 0.867 / 0.929 | 角色样本不足 |
| memory / 60,000 | 0.878 / 0.890 | 0.988 / 0.986 | 0.941 / 0.842 | 1.442 / 0.710 |
| memory / 120,000 | 0.865 / 0.862 | 0.971 / 0.966 | 0.386 / 0.505 | 1.191 / 1.457 |
| sync / 250 | 0.889 / 0.889 | 0.999 / 0.998 | 0.582 / 0.517 | 角色样本不足 |
| sync / 2,000 | 0.808 / 0.840 | 0.985 / 0.987 | 1.054 / 1.128 | 角色样本不足 |
| sync / 8,000 | 0.848 / 0.861 | 0.970 / 0.975 | 0.898 / 0.852 | 角色样本不足 |

Memory 120k/s 的读 E2E P99.9，Nazo/Redis 五轮比值为 6.122、1.191、0.066、1.025、4.299；Nazo/Valkey 为 10.199、1.018、1.457、0.742、2.133。P99 中位改善与 P99.9 越线同时存在。Memory 60k/s 下同一角色相对 Redis 的配对中位比为 1.442。该观察器缺少 reactor、命令、存储的分段时戳，无法据此定位首次积压原因。

Memory 240k/s 时，每臂每轮计划 1,440,000 个请求。各臂中位截止完成率 Nazo 90.99%、Redis 80.64%、Valkey 79.15%；客户端 FIFO 拒绝率中位分别为 7.87%、17.08%、18.57%。三方实际工作量不同。原始进程都保留，可评价给定压力下的交付行为，该格没有等完成量的 CPU/尾延迟配对。

Sync 250/s 时写角色 E2E P99 相对 Valkey 的配对中位比 1.121，2k/s 时读角色为 1.128。8k/s 各臂均完成全部工作，Nazo 读写 P99 的配对中位数均对两方有利。每个 Sync 进程总人口至多 48,000，读与写的 P99.9 均无合格样本。强同步的成功响应合同与内部发布、首错、跨键事务及物理断电语义须分别判定。

![Memory 服务的截止交付率与五轮读端到端 P99.9 配对比](memory-curves.png)

左图的点是五轮中位，竖线为最小至最大值。右图各点对应一个独立配对，短横线为五轮配对中位，纵轴为对数刻度。

## 复现一个不利配对

记录 `04-60000-nazo` 的读 E2E P99.9 为 9.093 ms，对应 `04-60000-redis` 为 1.055 ms。两者使用同种子、同工作量和同观察器。复现时先按 `.github/workflows/u51-arrivals.yml` 构建固定部署与 driver，再从原始归档中提取该次命令。下例创建新结果目录，原始重复保留。

```sh
python3 research/51-frozen/open/minimal_arrival.py open-memory.zip 04-60000-nazo \
  --server /absolute/frozen/nazo-state-server --driver /absolute/driver/service-load \
  --study /absolute/49d1cd59/research/75-service --out /absolute/new/nazo-diagnostic
python3 research/51-frozen/open/minimal_arrival.py open-memory.zip 04-60000-redis \
  --server /absolute/redis-8.12.0/src/redis-server --driver /absolute/driver/service-load \
  --study /absolute/49d1cd59/research/75-service --out /absolute/new/redis-diagnostic
```
