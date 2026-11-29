# #42：最低必要成本与完整状态路径研究报告

日期：2026-11-29（Asia/Shanghai）。独立分支 `research/issue42-paid-location`，草稿 PR #43。Rust **1.100.0 / Edition 2024**。本报告记录一个已完成、可恢复的有限研究包；更高性能的研究目标继续开放。

## 1. 结论与选择

**本轮没有获得同时显著超越 Baseline 和 Kevy Embedded 的通用替代引擎。** 因此保留成熟的 Baseline 普通路径作为起点，不将 Box/arena、直接四槽原生表或分组 Swiss 升为默认方案，也不为原创性或理论统一继续扩大构造。

真实保留下来的局部收益是：等宽正向提示减少表示成本；直接普通读取删除实际编译产物中的临时准备路径；分组 Swiss 使用现成 SIMD 字典并保留细粒度稀疏过期优势。它们各自仍有完整路径代价，不能相互替代为整体胜利。大内联对象的增长/删除表明，去掉一层指针可能增加移动和空容量保留；Box 仍是必要强对照。

新增 **12 个已完成矩阵、1,687 条逐运行观测**：C1 285，C2 native 441，C2 external 576，C2 lifecycle 100，C3 native 189，C3 默认 Baseline external 96。#37 的 1,347 条历史观测完整保留，没有重跑、覆盖或筛选。所有新矩阵均有成功完成收据；不存在用较快重跑替换慢结果的处理。

本报告表格通常给出三次运行中位数；全部单次值及 min/median/max 见各独立审查文件。计数版 census 每配置只有一次，不能当作三次计时分布。吞吐阶段不做逐操作计时；P95/P99/P99.9 来自独立闭环延迟阶段，不从吞吐倒数推算，也不合并不同重复的百分位。

## 2. 继承边界与必要语义

#37 固定父提交为 `1913b57fa0e561acf9b83e95c1f75e26e9434886`。初始 P/Q/I 冻结记录与本轮中新发布成果分别保存在 [PQI_REFRESH.md](audit/PQI_REFRESH.md)，避免把后来发表的证据倒灌成 C1 设计时已知事实。

最新已读取的完成证据：P Round 6 最终恢复点 `2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9`，其 R5 数据仍固定为 `98466791c8bf957151604f7786b564a4ac48e89e`、实现源仍为 `64a6e84822312dd063ddc85bf4a1267eb6d156f1`；Q Round 6 R3 `dcd79a70eea2dbd3939fddb242e87d7d79342efc`；I 仍为 `f069b7c3d36924916228ff1df2b6bf03745fe44e`，后续 #40 没有新增评论。P 的 inline reader admission 在纯读、部分独立写场景有收益，普通混合读仍显著回退；其最终报告将 26,544/8,532 明确为含空值和重复次数的 summary 单元格，并非全为数值。Q 已停止颜色地址构造，并保留普通 inline 成熟结构与长键 hash 缓存的证据。这些成果没有被强行融合进本轮引擎，也没有重复其矩阵。

普通引擎合同保留任意 Eq+Hash 与完整哈希碰撞、non-Clone 原生值、受保护回调借用、拥有值的提取、精确排他 TTL、续期、声明键 FnOnce 原子事务，以及已有持久化 origin/commit 规则。普通值可在借用结束后移动；永久地址稳定、长时间全状态快照、全局 expected-View CAS 不是默认附加要求。

与 Kevy 的等价范围是借用字节读取和覆盖写入，不宣称其与 non-Clone 原生提取、跨键事务、过期删除或同步持久化合同等价。native 事务/生命周期分别由同语义的 Baseline 和研究实现对照。当前硬件矩阵不证明持久化介质的吞吐或掉电安全。

## 3. 第一性原则：哪些成本能删除

完整推导见 [MINIMUM_COST.md](theory/MINIMUM_COST.md) 和 [FOUNDATIONS.md](theory/FOUNDATIONS.md)。一个普通命中需要已观察的键信息、定位、精确身份、当前借用权限，以及有有限 TTL 时的时间判断。负查询若已证明字典中不存在键，可不访问 native value/deadline。已准备查询能复用付过费的 hash/候选位置，但准备、首次解析、失效与再验证仍计费。

两个具有相同 key/hash/placement 的合法状态，可以只因另一个居民的独立 TTL 不同而具有不同过期集合。因此任意 TTL 不能仅由 hash 推导；必须观察原生期限，或维护有成本的保守证据。一次 hash 可用于分片、Swiss probing 和逻辑组选择，但这不证明只有一次实际 load/cache-line transaction。

native-Instant 界与编码时间界严格区分量纲。删除/延长无需立即提高保守下界；插入、缩短及跨组移动须给接收组正确证据。按 hash 位划分逻辑组，使 Swiss 内部桶搬移不改变过期成员关系；这是使用成熟算法简化证明的理由，不是原创性主张。一般 source-envelope 方案仍未实现，其假阳性扫描债务明确保留。

提示坐标只有在新 guard 下验证 bounds、occupancy、完整 hash 和精确 key 后才能使用；失败回退到普通查找，不缓存负结果。当前键语义允许删除后同键的新 incarnation，因此不为此额外引入 generation。NonZero 编码的容量界、唯一性、fat-key 宽度与 lifetime 前提均已证明和审查。

## 4. C1：直接普通读与等宽提示

固定源 `4a1eaea9987341888b497be5aafbee671c5c1381`。同一 ELF 保留 old/direct 与 old/narrow 控制，两个规模、三轮，210 吞吐与 75 尾延迟记录。独立整数轨迹和汇总核对见 [C1_SOURCE_REVIEW.md](audit/C1_SOURCE_REVIEW.md)、[c1-independent-checks.json](audit/c1-independent-checks.json)。

65,536 u64 键：普通 Box 57.481→55.737 ns，arena 55.971→57.262 ns，Baseline 30.913 ns。实际编译产物确实删除临时 builder 调用，但 arena 普通读没有改善，不能据源码更短宣称总成本更低。负查询 Box 27.719→24.851 ns，arena 26.560→24.409 ns，Baseline 23.237 ns。

u64 正向提示统一为 32B（旧 Box 48B、arena 40B；fat str 提示为 40B）。完全解析后的 hot read：Box 41.833→36.603 ns，arena 25.490→24.485 ns，Baseline 27.002 ns。首次解析、构造及部分 warmup 单列，未把命中后复用当作免费普通查询。arena direct miss 的 P99.9 387 ns 高于 old 265 ns；Box narrow hot 的 534 ns 高于 old 423 ns，坏尾部没有删除。

## 5. C2 native：从读取到事务和完整过期周期

源 `a3afa0c9bb227fd829f8ea0b6c16d76f01847163`；实际 ELF `be914efa3aec810ff274908a0534b8a6360e209082222fa1c57e0d9527f67857`。294 吞吐 +147 延迟记录；所有实现用同一 DefaultHasher、u64 key/value、16 guards、精确终态检查。grouped-16 的全部结果同样保存在独立报告中。

以下是 65,536 个键的同批次结果。churn 是删除+插入完整周期；tx2 是完整双键原子事务；sparse-expire 是续期为到期、完整 sweep(16)、核对删除并重插的周期。Baseline 的 renew 使用 scalar-copy update，不能推广为 non-Clone TTL-only 续期对照。

| 操作 / ns | baseline | box-direct | arena-direct | direct-native | grouped-64 | grouped-256 |
| --- | --- | --- | --- | --- | --- | --- |
| read | 32.709 | 57.833 | 57.260 | 54.021 | 42.405 | 40.827 |
| miss | 22.241 | 26.343 | 28.481 | 31.808 | 22.801 | 23.183 |
| ttl-read | 83.173 | 144.738 | 114.567 | 99.916 | 102.208 | 101.334 |
| renew | 89.246 | 142.994 | 124.578 | 110.525 | 110.296 | 108.013 |
| churn | 64.210 | 128.461 | 127.030 | 119.294 | 85.480 | 83.486 |
| tx2 | 142.430 | 178.677 | 204.798 | 175.874 | 159.842 | 156.773 |
| sparse-expire | 14735.247 | 1873.334 | 1838.510 | 1898.798 | 1076.983 | 1655.788 |

| 操作 | Baseline P95 / P99 / P99.9 ns | grouped-64 P95 / P99 / P99.9 ns |
| --- | --- | --- |
| read | 133 / 181 / 313 | 193 / 270 / 414 |
| miss | 76 / 134 / 211 | 93 / 125 / 255 |
| ttl-read | 150 / 205 / 356 | 180 / 251 / 385 |
| renew | 142 / 188 / 319 | 191 / 287 / 418 |
| churn | 153 / 199 / 323 | 202 / 284 / 418 |
| tx2 | 198 / 251 / 407 | 273 / 379 / 566 |
| sparse-expire | 51913 / 115928 / 340718 | 1352 / 1497 / 41172 |

grouped-64 相比旧目录缩小普通读、增删和事务代价，完整稀疏周期从 Baseline 的 14,735.247 ns 降到 1,076.983 ns；但普通读仍为 42.405 vs 32.709 ns，churn 85.480 vs 64.210 ns，tx2 159.842 vs 142.430 ns，不能作为通用替代。实际 CPU、RSS/PSS 以及所有范围见 [C2_NATIVE_NUMERICAL_REVIEW.md](audit/C2_NATIVE_NUMERICAL_REVIEW.md)。某次 grouped-256 miss P99.9 为 20,698 ns，grouped-64 tx2 为 21,480 ns；均保留在逐运行数据中。

## 6. C3：直接保留既有 Baseline，改变现成分片参数

Baseline 构造器的原有默认值是 **256 shards**。C2 的 16 是为匹配各候选 guard 数的受控配置，不能称为默认 Baseline。C3 只追加 64/256/1024 三种原生配置，复用同一 C2 ELF，没有改变引擎或重跑 16-shard 对照；126 吞吐、63 延迟记录。

一次完整 sparse sweep 必须访问全部 S 个 shard。均匀占用、一个到期居民下，粗模型为 aS+bN/S+c；减少候选记录扫描会增加 guard 检查。该模型不是 CPU 指令下界。65,536 个键结果如下：

| 分片数 | 普通读 ns | miss ns | tx2 ns | 完整过期周期 ns | CPU ns/过期周期 | 过期 P95 / P99 / P99.9 ns |
| --- | --- | --- | --- | --- | --- | --- |
| 64 | 38.577 | 29.101 | 168.587 | 4538.988 | 4539.837 | 10790 / 62317 / 283968 |
| 256 | 36.911 | 34.644 | 152.270 | 6014.976 | 6014.666 | 6623 / 35831 / 172122 |
| 1024 | 55.902 | 25.496 | 157.174 | 17588.348 | 17497.947 | 19508 / 79029 / 315172 |

64 shards 的稀疏吞吐最好，256 的相应尾部更低，1024 没有形成整体优势。相比 C2 grouped64 的差异只能作为跨批次探索性对照，不能假装是同期完整随机实验。普通操作同样没有随分片数单调改善。全部范围、源码绑定与独立复算见 [C3_BASELINE_SHARDS_NUMERICAL_REVIEW.md](audit/C3_BASELINE_SHARDS_NUMERICAL_REVIEW.md)。

## 7. C2 / C3 字节完整路径与 Kevy Embedded

C2 源仍为 a3afa0c，实际 ELF `34da3b93748e4e245a610287ed2c660de4e537880b6bcf6be17e2f2f2d333d9b`，Kevy Embedded 固定 7.0.0。65,536 个 16B 键、64B payload；同一借用读/复制覆盖写语义，16 shards，1/4 workers。hot 为 90% 从前 64 个键选择、10% 全局选择。不同实例使用各自正常的随机哈希状态；这比较公开完整实现，不隔离某一条 SIMD 指令的因果收益。

每个 payload 的 bytes 2..10 编入完整键编号，初值 byte 1 与目标不同。每个 worker 的读写数、checksum 与轨迹独立重放；结束后每个键、每个 payload 字节均核对。读只消费 length/首尾字节，完整终态和独立语义测试补足其不能单独证明全部正确性的边界。

吞吐每 worker 3,000,000 次，尾部每 worker 100,000 次，三轮，共 288+288 行。下表单位 **M completed ops/s**，三次中位数。

| worker / 分布 / 操作 | baseline | box-direct | arena-direct | direct-native | grouped-swiss | kevy |
| --- | --- | --- | --- | --- | --- | --- |
| 1 / uniform / read | 7.393 | 5.917 | 5.806 | 5.759 | 3.830 | 10.686 |
| 1 / uniform / mixed50 | 6.036 | 5.134 | 5.474 | 5.431 | 5.258 | 6.747 |
| 1 / uniform / write | 6.156 | 4.775 | 4.888 | 4.031 | 4.970 | 5.021 |
| 1 / uniform / ttl_read | 5.790 | 4.239 | 4.335 | 5.105 | 4.729 | 5.843 |
| 1 / hot / read | 18.057 | 12.356 | 16.886 | 18.535 | 11.075 | 21.582 |
| 1 / hot / mixed50 | 12.230 | 13.631 | 11.704 | 13.200 | 10.617 | 10.303 |
| 1 / hot / write | 12.147 | 10.869 | 11.669 | 13.437 | 10.274 | 9.325 |
| 1 / hot / ttl_read | 11.220 | 10.755 | 10.833 | 11.456 | 9.650 | 9.692 |
| 4 / uniform / read | 15.745 | 10.043 | 13.439 | 14.529 | 9.616 | 21.522 |
| 4 / uniform / mixed50 | 9.809 | 8.180 | 9.185 | 10.044 | 9.518 | 7.246 |
| 4 / uniform / write | 10.506 | 9.638 | 9.477 | 9.232 | 8.809 | 7.744 |
| 4 / uniform / ttl_read | 14.814 | 10.143 | 11.878 | 13.845 | 13.242 | 16.749 |
| 4 / hot / read | 29.428 | 30.957 | 23.575 | 29.978 | 27.538 | 32.998 |
| 4 / hot / mixed50 | 13.751 | 12.832 | 12.559 | 13.862 | 11.347 | 9.081 |
| 4 / hot / write | 14.227 | 13.074 | 11.665 | 13.325 | 13.159 | 8.002 |
| 4 / hot / ttl_read | 23.762 | 24.273 | 23.002 | 24.164 | 23.813 | 17.792 |

读取与写入赢家分化，grouped Swiss 的稀疏优势没有变成无 TTL 字节路径优势。没有把局部热写结果加权成一个总体胜分。

下表同时给出选定完整场景的 CPU 与尾部，完整其余指标及所有范围见 [external 独立审查](audit/C2_EXTERNAL_RESULT_REVIEW.md)。CPU 为吞吐阶段 CLOCK_PROCESS_CPUTIME_ID / 成功操作数；尾部来自另一计时阶段。

| worker/分布/操作 | 实现 | CPU ns/op（吞吐阶段） | P95 / P99 / P99.9 ns（单独尾部阶段） |
| --- | --- | --- | --- |
| 1/uniform/read | baseline | 135.264 | 344 / 444 / 642 |
| 1/uniform/read | grouped-swiss | 247.354 | 417 / 537 / 860 |
| 1/uniform/read | kevy | 93.564 | 362 / 469 / 1569 |
| 4/uniform/read | baseline | 250.301 | 380 / 460 / 636 |
| 4/uniform/read | grouped-swiss | 410.710 | 421 / 514 / 734 |
| 4/uniform/read | kevy | 183.120 | 300 / 381 / 551 |
| 4/uniform/mixed50 | baseline | 314.017 | 443 / 606 / 43515 |
| 4/uniform/mixed50 | grouped-swiss | 357.747 | 513 / 780 / 37356 |
| 4/uniform/mixed50 | kevy | 328.013 | 438 / 624 / 11392 |
| 4/uniform/write | baseline | 313.844 | 451 / 593 / 2604 |
| 4/uniform/write | grouped-swiss | 363.542 | 498 / 671 / 60870 |
| 4/uniform/write | kevy | 395.648 | 575 / 824 / 31724 |
| 4/hot/write | baseline | 241.952 | 430 / 603 / 1370 |
| 4/hot/write | grouped-swiss | 247.170 | 484 / 699 / 29663 |
| 4/hot/write | kevy | 354.105 | 635 / 1224 / 32837 |

C3 固定追加原有默认 **Baseline256**，复用同一 external 源和 ELF，48+48 行；不是按 native 结果选最有利的分片数。下表仍为 M completed ops/s，其与上表属于跨批次对照。

| worker / 分布 | read | mixed50 | write | ttl_read |
| --- | --- | --- | --- | --- |
| 1 / uniform | 7.078 | 5.955 | 5.698 | 5.151 |
| 1 / hot | 16.224 | 13.389 | 12.387 | 10.702 |
| 4 / uniform | 16.325 | 12.961 | 11.325 | 13.540 |
| 4 / hot | 30.914 | 15.251 | 15.799 | 25.484 |

追加批次的 256-shard 配置在部分四 worker 写入/混合场景中位吞吐更高，但不能仅据跨批次差异归因于 shard 数；单 worker 或全部读取场景也未一致提高。C3 的 P95/P99/P99.9、CPU、RSS/PSS 与所有单次结果完整保留。全过程没有增加后台 reaper；Kevy 的当前 live-TTL 字节控制不代表过期回收或同步持久化比较。

## 8. 原生对象的完整生命期、真实分配与容量保留

census 源冻结 `572289e8c6df01c376f8f953f8bb6a5403bb7272`；plain System 与 glibc-usable 两个独立 ELF。五引擎、scalar/owned64/inline4096，共 25 配置，plain 三轮75行，计数一次25行。每个 payload 都包在同一个 non-Clone、带身份与真实 Drop 的 wrapper 内，两个版本都保留构造/析构计数；不能把其时间直接混入无 wrapper 的 u64 基准。

六阶段包括无 Store 基线、零容量构造、插入 N、再插入 N（真实增长）、删除并析构全部 2N、Drop 空 Store。插入端点完整校验五个声明样本的 payload；删除检查每个返回身份，不将对每个 4KiB payload 的完整扫描藏在删除时间里。下表完整生命周期时间为每次 plain 运行各付费阶段时间之和的三次中位数，排除端点验证/采样/序列化。

| payload / 最终插入数 | 实现 | 增长后 requested MiB | 增长后 usable MiB | 删空后 retained requested MiB | 完整生命周期 ms（plain） |
| --- | --- | --- | --- | --- | --- |
| scalar / 131,072 | baseline | 12.252 | 12.310 | 12.252 | 39.106 |
| scalar / 131,072 | box | 11.004 | 12.067 | 5.004 | 32.482 |
| scalar / 131,072 | arena | 13.629 | 13.738 | 13.629 | 29.744 |
| scalar / 131,072 | direct | 17.002 | 17.064 | 17.002 | 41.327 |
| scalar / 131,072 | grouped-swiss | 17.791 | 17.814 | 17.791 | 39.816 |
| owned64 / 131,072 | baseline | 24.252 | 25.314 | 16.252 | 52.826 |
| owned64 / 131,072 | box | 21.004 | 23.066 | 5.004 | 48.976 |
| owned64 / 131,072 | arena | 24.504 | 25.629 | 16.504 | 38.566 |
| owned64 / 131,072 | direct | 29.002 | 30.065 | 21.002 | 65.882 |
| owned64 / 131,072 | grouped-swiss | 31.541 | 32.564 | 23.541 | 95.517 |
| inline4096 / 8,192 | baseline | 64.643 | 64.689 | 64.643 | 59.487 |
| inline4096 / 8,192 | box | 32.629 | 32.629 | 0.316 | 18.347 |
| inline4096 / 8,192 | arena | 46.766 | 46.828 | 46.766 | 25.488 |
| inline4096 / 8,192 | direct | 64.814 | 64.876 | 64.814 | 80.037 |
| inline4096 / 8,192 | grouped-swiss | 92.934 | 92.936 | 92.934 | 83.991 |

表中的增长后/删空后字节均扣除了该进程无 Store 基线。25/25 个计数配置在 Drop Store 后 requested 和 usable 活跃字节均精确回到基线；这不是说 RSS 也归零。GlobalAlloc 计数覆盖实际 Rust allocator 入口，GNU usable 有明确 Linux GNU/System/no-interposition 前提；不覆盖 allocator 内部 realloc 的瞬时旧新块重叠、直接 libc 分配或已释放但未退回 OS 的页。requested、usable、容器容量和 RSS/PSS 不互相冒充。

Box 对 4KiB 内联对象的增长和删空保留更合适；直接原生表与 grouped Swiss 的实际占用和生命周期耗时反而更高。源码表明增长需要搬运原生 Records，但本轮没有累计搬运字节或指令，不能把耗时差直接表述为已测移动流量。scalar/owned64 的生命周期也有各自取舍。因此最短普通查找不等于最小总内存或最短增长路径。完整 allocation/reallocation 数量、峰值、CPU、端点、三个重复范围见 [C2_CENSUS_NUMERICAL_REVIEW.md](audit/C2_CENSUS_NUMERICAL_REVIEW.md)。

## 9. 证明、审查、测试和证据强度

实现源、proof/source review、作者语义 gate、实际 ELF 检查与数据独立复算分别保留，不把同一作者的多次检查称为多个独立审查。direct-native 与 grouped Swiss 使用安全 Rust 容器和 guard；新增别名/位编码均不赋予借用权。完整碰撞、增长、stale hints、暂停回调、native Drop、事务一次回调和持久化 origin 的测试与来源分别在 crate 和审查文件中。新 CI 固定 Rust1.100.0：direct-native/grouped-swiss 运行 fmt、strict Clippy 和 debug/release tests；四个 harness 运行 fmt 与 strict Clippy，各自语义 smoke 另有收据。原集成研究与主项目 CI 同样通过，见 [CI_GATE.json](audit/CI_GATE.json)。未经外部独立审查不合并 main。

独立数值核验覆盖 C1、C2 native、C2/C3 external、census、C3 native 全部矩阵。external 的独立小 Rust oracle 重放 94,203,200 个 worker 模型步骤，复用同轨迹预测而不重跑引擎，核验每个键的预期终态。原始逐操作时间向量没有归档，因此可核对样本数、百分位次序与聚合算术，不能从现有聚合重建原始分位数。这一限制与已验证的 exact-state/trace 不混淆。

当前 guest 报告 Xeon8573C / 九个逻辑 CPU，亲和性可设置；硬件 PMU 未准入，物理独占、拓扑与 NUMA 未证实。CLOCK_PROCESS_CPUTIME_ID、wall time、allocator 计数和 OS 内存观测是真实测量，不能冒充 retired instructions、cache/coherence traffic 或独占裸机排名。#35 门继续开放。闭环延迟不是指定到达过程下的服务尾延迟。

## 10. 保留、舍弃和下一条具体成本

保留 Baseline 普通 inline Swiss 路径、当前 guard/精确 TTL/事务语义；保留等宽正向提示和成熟 group-min 稀疏过期作为条件候选。停止将直接四槽/native ownership 层、颜色地址或 source-envelope 的统一作为必须达成的目标。没有一个候选凭局部成绩被选为默认替代。

下一个最小候选是 grouped 全局扩组时的预留容量：新组均值约 TARGET/2，却为每组预留 TARGET。静态分析表明 TARGET64 的两种请求通常对应128/64 buckets、112/56 可插入容量；减少预留会让后续 leaf 更早搬运约56条 native 记录。它尚未实现或测量，尤其不能用内存下降掩盖4KiB对象新增移动，见 [NEXT_CAPACITY_NOTE.md](audit/NEXT_CAPACITY_NOTE.md)。只有能在完整生命周期付费后保留收益，才值得继续。

P 的新 inline admission 也只作为明确读多/固定参与者条件的独立候选：O(P) writer scan、O(SP) slots 和混合读回退仍需收费，不预先与 TTL/定位融合。下一轮只处理这些已观察到的具体成本，遵循 [DECISIONS.md](DECISIONS.md)，不重复完成矩阵或被否定路线。

## 11. 恢复与历史可验证性

[RESUME.md](RESUME.md) 列出当前入口和所有冻结点。[hardware/results](hardware/results) 保存全部新逐运行聚合与完成收据；[audit](audit) 保存独立复算、完整范围、实际 source/ELF 绑定与审查范围。#37 旧证据保持其原始冻结点。

所有性能阶段结束后，只对旧 prototype/arena 的 lib.rs reexport 做 rustfmt 换行以修 CI，未改算法。历史审计明确绑定格式化前各自的 Git 源与实际 ELF；当前文件的字节不被谎称等于历史构建源。严格 historical checker 若要求当前工作树匹配，须在相应冻结源上重建/复核，不能覆盖旧记录、放宽 hash 检查或把不同源码运行拼成同一矩阵。
