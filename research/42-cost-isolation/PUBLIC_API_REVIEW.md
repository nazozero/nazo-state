# 80 个公开 API 进程：独立复核

结论：这批完整公开 API 证据不支持将 tiny `352140a` 晋级。相对 af3，目标 tx2 的吞吐/CPU 优势不稳定，普通 mixed50 与独立延迟 pass 出现反向。与三个官方参照在本次 tx2 成功路径的显著差距成立于所测部署和接口合同；它不能证明 tiny 对 baseline 的增量收益，也不能外推所有工作负载或故障合同。

## 身份、计数与合同

- baseline `af3f425c13d345e168eddb91dec60ee53baee237`；tiny `352140a095a9ea7e0bea85356b6a6bca3704480e`。两个源树的全部 34 个输入文件按 BUILD/SOURCE_MANIFEST SHA 核对，只有 `src/store.rs` 不同；完整 acceptance 源码相同。Rust 1.100.0 / Edition 2024；release debug=2、thin LTO、一个 codegen unit。
- baseline/reference-driver ELF `e51d39388704843ce70b7208358a52fd5f5003072d0095cec52aca1c9a9dba98`；tiny ELF `de3bc443d10704f831b5d4274ba6ce9e2fcb504e88ec30e2c5de8de189af5ca3`。官方 Redis/Valkey ELF 和锁定的 15 个 Kevy 7.0.0 crate SHA 也已核对；没有重复解包历史归档。
- PLAN 恰好 80 项，80 份 receipt/stdout/stderr 逐一绑定；原始 stdout/stderr SHA 一致；全部 returncode=0、stderr 为空、warmup/measurement errors=0、最终逐键 oracle 通过。计时 API 操作总数 1,549,856,192；不把不同 workload/pass 的数量合成性能分数。
- 每轮 4 callers、256 shards、65,536 keys、pipeline=1；每个 cell/pass 有 5 个独立进程，计划顺序轮换。taskset 将进程/子进程限制在共同 0–3 CPU 集，不逐线程固定、不证明硬件独占；request seed 不固定 RandomState 或物理 hash 布局。
- 普通面板为 Vec64：read 借用检查 fingerprint，changing_write 在 worker 所有键上交替两个版本；mixed50 重复写 version one，不能称为每次都改变值的混合写。最终每轮 oracle 检查完整 65,536 个 payload。
- tx2 为两个整数计数器 +1/−1：Nazo `i64` 两键 transaction；官方 Kevy 7.0.0 `atomic_all_shards`；Redis 8.12.0 / Valkey 9.2.1 的 TCP EVALSHA。`--payload 64` 是共用 Data 配置，不是 64B 事务值。每轮逐键净 delta oracle 包含 warmup 和 measurement；不只检查总和。
- 对照合同限预验证成功路径；没有任意 callback 失败/rollback、TTL、持久化或 crash 等价证明。Kevy 公开 API 保护所有 256 shards，Nazo 只声明参与键；服务器还承担协议/传输。这是完整公开接口和部署成本，不是同一内部算法/纯 engine 的效率排名。
- 20 个服务器进程均实读 CONFIG 确认 appendonly=no、io-threads=1、maxmemory=0/noeviction、hz=10 等八项设置；appendfsync=always 在 AOF 关闭时不构成 Sync 测试。snapshot 由启动参数 `--save ""` 关闭，原 harness 没有另行 CONFIG GET save。Valkey INFO 的 sha=00000000、dirty=1 原样保留，采用已有官方 tag/archive 来源，不伪称本次可复现重建。

## 资源窗口与独立复算

吞吐使用每轮实际 max(worker elapsed, configured interval)，CPU 使用实际 process-clock 差值加服务器 proc-tick 差值，再除以该轮实际完成操作数；没有把采样 wall 时间当 CPU 或按名义 2/5 秒硬除。JSON 同时保留工作 wall 和单独的 client CPU-clock wall（含完成消息），分别计算平均 core 数。服务器 proc 端点在 client 窗口外侧读取，独立服务器 wall 未被原始数据记录；不能声称纳秒精确对齐。
全部 80 个 measured client CPU 窗口 ≥50 ms；最短 784.726 ms。RSS/PSS 是整个 caller/runtime/dataset/worker 加受管 server 的观测采样峰值；每约 100 ms 取样并包含端点。已验证端点和分进程峰值上下界，内部逐次内存采样未写入 raw，不能独立重建连续真实峰值。data_only/setup/lifetime VmHWM 不替代 measured sampled peak。

## 各引擎五轮绝对值

以下为每个引擎独立五轮的 median [min, max]，不是配对比值。资源仍为 whole application/client+server。

### Throughput pass 绝对值

| workload | 引擎 | 吞吐（百万 API/s） | 总 CPU（ns/API） | sampled RSS（MiB） | sampled PSS（MiB） |
|---|---|---|---|---|---|
| read | baseline | 16.314 [13.308, 20.954] | 244.7 [190.5, 299.9] | 33.090 [33.090, 33.098] | 32.419 [32.419, 32.425] |
| read | tiny | 15.922 [15.392, 23.222] | 250.5 [171.6, 258.9] | 33.094 [33.086, 33.152] | 32.423 [32.415, 32.481] |
| changing_write | baseline | 10.091 [9.226, 11.826] | 387.2 [324.2, 421.1] | 33.309 [33.250, 33.441] | 32.638 [32.579, 32.771] |
| changing_write | tiny | 9.981 [9.174, 12.840] | 388.4 [301.4, 428.8] | 33.309 [33.250, 33.637] | 32.638 [32.579, 32.966] |
| mixed50 | baseline | 11.294 [8.409, 11.921] | 339.2 [317.1, 452.1] | 33.367 [33.250, 33.375] | 32.696 [32.579, 32.704] |
| mixed50 | tiny | 9.338 [8.673, 12.492] | 414.7 [305.2, 442.3] | 33.367 [33.246, 33.566] | 32.696 [32.575, 32.896] |
| tx2 | baseline | 13.523 [12.845, 16.859] | 270.9 [224.0, 282.6] | 26.301 [26.031, 26.367] | 25.630 [25.360, 25.696] |
| tx2 | tiny | 13.060 [10.892, 18.752] | 281.5 [198.5, 344.5] | 26.297 [26.035, 26.363] | 25.626 [25.362, 25.692] |
| tx2 | kevy | 0.156 [0.147, 0.160] | 8277.8 [8088.6, 8645.6] | 29.609 [29.492, 29.621] | 28.938 [28.821, 28.950] |
| tx2 | redis | 0.073 [0.064, 0.085] | 20588.4 [17107.9, 22227.6] | 31.910 [31.879, 32.027] | 30.349 [30.317, 30.466] |
| tx2 | valkey | 0.080 [0.064, 0.082] | 18198.0 [16873.0, 22555.0] | 30.453 [30.344, 30.539] | 28.888 [28.778, 28.974] |

### 独立 latency pass 的 aggregate 分位绝对值

| tx2 引擎 | P95（µs） | P99（µs） | P99.9（µs） |
|---|---|---|---|
| baseline | 0.550 [0.421, 0.621] | 0.731 [0.601, 0.812] | 2.415 [1.933, 14.031] |
| tiny | 0.510 [0.461, 0.571] | 0.681 [0.611, 0.751] | 2.603 [1.923, 13.031] |
| kevy | 60.479 [54.911, 63.807] | 102.463 [95.807, 109.823] | 333.567 [298.495, 3436.543] |
| redis | 78.847 [74.687, 80.127] | 120.959 [118.975, 132.735] | 356.351 [301.311, 513.279] |
| valkey | 84.799 [79.423, 89.087] | 145.023 [131.199, 150.911] | 483.071 [359.935, 706.559] |

## 同轮配对比值

下面都是同 cell、同 pass、同 round 的 tiny/reference 比值，再取五轮 median [min, max]；末项是有利次数/5（吞吐 >1，其余 <1，等值不计有利）。`median(tiny_i/reference_i)` 不等于两个引擎各自 median 相除，不能从上一节的绝对 median 反算本节配对结论。不减除 generator、A/A 或公共 harness 成本。

### 吞吐 pass（无逐请求计时，2 秒）

| workload | 参照 | 吞吐 | 总 CPU/op | sampled RSS | sampled PSS |
|---|---|---|---|---|---|
| read | baseline | 1.108 [0.870, 1.253]; 3/5 | 0.901 [0.804, 1.147]; 3/5 | 1.000 [1.000, 1.002]; 2/5 | 1.000 [1.000, 1.002]; 2/5 |
| changing_write | baseline | 0.997 [0.936, 1.086]; 2/5 | 0.999 [0.930, 1.076]; 3/5 | 1.000 [0.996, 1.010]; 2/5 | 1.000 [0.996, 1.010]; 2/5 |
| mixed50 | baseline | 0.965 [0.758, 1.486]; 2/5 | 1.055 [0.675, 1.330]; 2/5 | 1.000 [0.996, 1.006]; 2/5 | 1.000 [0.996, 1.006]; 2/5 |
| tx2 | baseline | 1.010 [0.845, 1.112]; 3/5 | 0.996 [0.886, 1.222]; 3/5 | 1.000 [0.995, 1.000]; 2/5 | 1.000 [0.994, 1.000]; 2/5 |
| tx2 | kevy | 84.036 [69.185, 120.059]; 5/5 | 0.034 [0.024, 0.042]; 5/5 | 0.888 [0.879, 0.892]; 5/5 | 0.885 [0.876, 0.889]; 5/5 |
| tx2 | redis | 169.564 [154.808, 291.891]; 5/5 | 0.015 [0.009, 0.017]; 5/5 | 0.823 [0.813, 0.826]; 5/5 | 0.843 [0.832, 0.847]; 5/5 |
| tx2 | valkey | 182.770 [135.833, 261.279]; 5/5 | 0.014 [0.011, 0.020]; 5/5 | 0.861 [0.855, 0.867]; 5/5 | 0.885 [0.878, 0.891]; 5/5 |

### 独立 latency pass（tx2，每请求计时，5 秒）

此处的 CPU/吞吐来自插入逐请求计时的独立运行，只在本 pass 内比较，不和上表混排。

| 参照 | 本 pass 吞吐 | 本 pass CPU/op | sampled RSS | sampled PSS |
|---|---|---|---|---|
| baseline | 0.936 [0.886, 1.482]; 2/5 | 1.070 [0.684, 1.118]; 2/5 | 1.002 [0.992, 1.011]; 2/5 | 1.002 [0.992, 1.011]; 2/5 |
| kevy | 57.461 [51.971, 75.805]; 5/5 | 0.051 [0.039, 0.059]; 5/5 | 0.888 [0.879, 0.892]; 5/5 | 0.885 [0.876, 0.889]; 5/5 |
| redis | 130.029 [107.376, 151.971]; 5/5 | 0.020 [0.017, 0.025]; 5/5 | 0.822 [0.813, 0.824]; 5/5 | 0.842 [0.832, 0.844]; 5/5 |
| valkey | 131.802 [119.865, 159.891]; 5/5 | 0.020 [0.016, 0.023]; 5/5 | 0.862 [0.857, 0.866]; 5/5 | 0.885 [0.880, 0.890]; 5/5 |

| 参照 | aggregate/write P95 | aggregate/write P99 | aggregate/write P99.9 |
|---|---|---|---|
| baseline | 1.038 [0.742, 1.211]; 2/5 | 1.027 [0.752, 1.133]; 2/5 | 1.347 [0.137, 5.396]; 2/5 |
| kevy | 0.009 [0.007, 0.009]; 5/5 | 0.007 [0.006, 0.007]; 5/5 | 0.006 [0.001, 0.040]; 5/5 |
| redis | 0.006 [0.006, 0.007]; 5/5 | 0.005 [0.005, 0.006]; 5/5 | 0.007 [0.005, 0.043]; 5/5 |
| valkey | 0.006 [0.005, 0.007]; 5/5 | 0.005 [0.004, 0.005]; 5/5 | 0.007 [0.003, 0.018]; 5/5 |

## HDR 与每个 population 的资格

锁定 `hdrhistogram 7.6.0` 的实际源码：rank=`max(1, ceil(q×N))`，正分位返回相应桶的 highest-equivalent 值；不是四舍五入、插值或猜测 nearest rank。复核逐桶验证 3 位有效数字的 inclusive-upper 格式、顺序、正 count、总量、最大值；从 raw aggregate/read/write 桶重算 P50/P95/P99/P99.9，全部吻合。

所有 25 个 latency 进程的 aggregate 和 write 各自 ≥100,000；tx2 两者的 histogram 完全相同。read 为空，保留 null；不把事务的 write population 误解为 `write_operations` 字段（tx2 计入 transactions）。所有 throughput/warmup histogram 均为空。

| 引擎 | aggregate/write 各自样本 min–max | 合格 aggregate/write 轮数 | 各轮合格 worker 数（0–4） | 最少单 worker 样本 |
|---|---:|---:|---|---:|
| baseline | 40,207,552–57,812,224 | 5/5 | 4, 4, 4, 4, 4 | 9,726,272 |
| tiny | 44,834,368–59,577,600 | 5/5 | 4, 4, 4, 4, 4 | 10,573,440 |
| kevy | 786,112–985,344 | 5/5 | 4, 4, 4, 4, 4 | 168,960 |
| redis | 381,504–417,664 | 5/5 | 2, 0, 1, 4, 4 | 92,608 |
| valkey | 359,232–390,016 | 5/5 | 0, 0, 0, 0, 0 | 88,960 |

aggregate 是同一轮同一 API population 的四个 worker histogram 合并，作为 aggregate 的资格独立成立；它不会使不足 100,000 样本的 worker 变成合格。worker 逐一按自己的样本数检查 P99.9/null，不跨 worker 或跨 round 池化补门。原 harness 没有输出 worker 原始 HDR 桶，因此其数值分位只能核对数量、顺序和 gate，不能声称独立重放 worker 分位值；独立数值复算已覆盖公开 aggregate/read/write 桶。

## 全部反向记录

以下列出 tiny 相对各参照至少一个指标反向的每一轮；完整七指标比值和等值项保存在 JSON。微小 RSS/PSS 反向也照录，不自动归类为噪声后删除。

| workload/pass | 参照 | round | 反向指标 |
|---|---|---:|---|
| read/throughput | baseline | 0 | throughput, cpu_ns_per_op |
| read/throughput | baseline | 1 | rss_kib, pss_kib |
| read/throughput | baseline | 2 | rss_kib, pss_kib |
| read/throughput | baseline | 3 | throughput, cpu_ns_per_op |
| changing_write/throughput | baseline | 1 | throughput, rss_kib, pss_kib |
| changing_write/throughput | baseline | 2 | throughput, cpu_ns_per_op |
| changing_write/throughput | baseline | 3 | rss_kib, pss_kib |
| changing_write/throughput | baseline | 4 | throughput, cpu_ns_per_op |
| mixed50/throughput | baseline | 0 | throughput, cpu_ns_per_op, rss_kib, pss_kib |
| mixed50/throughput | baseline | 1 | throughput, cpu_ns_per_op, rss_kib, pss_kib |
| mixed50/throughput | baseline | 4 | throughput, cpu_ns_per_op |
| tx2/throughput | baseline | 2 | throughput, cpu_ns_per_op |
| tx2/throughput | baseline | 3 | rss_kib, pss_kib |
| tx2/throughput | baseline | 4 | throughput, cpu_ns_per_op |
| tx2/latency | baseline | 0 | throughput, cpu_ns_per_op, p95_ns, p99_ns, p999_ns |
| tx2/latency | baseline | 1 | rss_kib, pss_kib |
| tx2/latency | baseline | 2 | throughput, cpu_ns_per_op, rss_kib, pss_kib, p95_ns, p99_ns, p999_ns |
| tx2/latency | baseline | 4 | throughput, cpu_ns_per_op, rss_kib, pss_kib, p95_ns, p99_ns, p999_ns |

最显著的 baseline 相对反向包括 mixed50 吞吐最低 0.758、CPU/op 最高 1.330；tx2 latency 的 P99.9 最高 5.396。五轮 P99.9 ratio 跨 0.137–5.396，既不能用中位数隐去最差轮，也不能由最低轮宣称更稳定。官方三个参照的同 cell/pass 比值在本样本全部有利，但 baseline 本已具有很大的公开接口优势，不能将这部分差距归因于 tiny 删除时钟。

## 产物与结论边界

`independent_public_api_review.py` 只读已有证据并写本报告/`PUBLIC_API_REVIEW.json`；588,598 项断言通过，80 run、55 paired-round comparison、11 aggregate comparison 全保留。没有构建、计时、重试、改 raw 或重跑历史研究。
本轮符合预定的五独立进程重复数，但不足以证明所有场景更快、更省 CPU、更省内存且尾部更稳。保持 af3 生产基线；tiny 的源码消除机制和调用计数结果仍有效，公开 API 的未复现与反向构成独立的负面证据。
