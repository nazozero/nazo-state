# 21101 原生删除与内存生命周期

**删空后二者都没有驻留键值，但默认不缩表。** 目标工作负载结束后，两次单删和原生双键删除仍各保留 19,137,536 B 分片表分配量，默认静置 PSS 差异在十几 KiB 量级。双键路径在删除区间另外产生 36,800,000 B 短命分配，总量不能加到静置 PSS。释放表与分配器退页是两个可单独观测的动作。

## 同源工作量和测量

生产基线为 726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63。直接读取 [#82 固定计划](https://github.com/nazozero/nazo-state/blob/8529bba/research/atomic-wire/performance/plan.json.gz)、[真实双删调度](https://github.com/nazozero/nazo-state/blob/8529bba/research/atomic-wire/performance/patch_atomic_client.py)及[原始键和值生成器](https://github.com/nazozero/nazo-state/blob/726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63/acceptance/closed/config.rs)。第一个计划压缩文件 SHA256 为 2262d90fe25b8b1d58c72d61360453d3a7c5069af77607d62aa76fd3f190fccf。协调器先用独立 Python 生成器逐字节核对 Rust 的 16,655,360 B 流，SHA256 为 b7f87212698476f720f591bdd81307bf3fe2ec05ac2686f2589c0d6e80d5ebff。清单固定实际 ELF。

先依原客户端顺序用 `Store<Vec<u8>, Vec<u8>>::with_shards(0, 64)` 填满 208,192 个键。缺省安全 RandomState。原组为四条连接各 1,024 热身组和 25,000 测量组。原生按组号递增执行，保留各连接顺序，相当于其合法轮转合并。历史四连接的全局到达顺序未记录。每组接受实际双键 `remove_many_owned`，或两次借键 `remove` 后立即释放返回值；后者用于分解成本，两个调用没有等价事务保证。每条双删应返回 2，分拆两次应各返回一个值，结束后用公开 read 核对所有 208,192 个位置均缺失。测量 4,096 组热身和 100,000 组固定删除，后者按四个等段记录，计时排除端点采样和结果输出。没有 TCP、生产后台维护或复填。

五种删除后策略 × 两路径，各五个关闭计数的独立进程。另有每格三个开启分配计数的独立进程，以及两个泛型析构见证，共 82 / 82 进程通过。CPU0 执行，CPU1 协调。本地 x86_64 Linux Docker / WSL2、GNU libc 2.41、Rust 1.100.0、Edition 2024、锁定 release thin LTO / 单 codegen unit。物理核独占未知；原生 CPU 结果不等于 #82 网络服务 CPU，更不能确定网络尾延迟原因。

探针只在归档后的临时源码追加 cfg 闸控观察方法，用 shard read guard 读取 HashTable::len、capacity 和 allocation_size。记录大小 72 B，64 个对齐 Shard 结构的 Box 为 8,192 B。capacity 是当前表对插入的容量指标，受删除标记影响；allocation_size 是实际原始表分配请求，不能用前者简单代乘。诊断屡次观测删除结束后 capacity 约 120,000 而 allocation_size 原样。原始 Store 源码无其它差异。详见 [观察补丁](evidence/observation.patch)。

同一 ELF 的 System 分配器包装在测量窗口按参数启停。栈上读取 /proc/self/smaps_rollup，mallinfo2 及源码观察均在相位边界。启用计数的 CPU 与普通 CPU 分列。小布局统计是 Rust 分配请求字节，不是 glibc 可用块、实际 memcopy 数量或物理 RSS。PSS/RSS 是实际端点、四段删除和短时静置的读取值，没有宣称全时序峰值。完整原始进程 stdout 与 ELF 保留在容器 /tmp/del-lifecycle-21101，工作区收录紧凑逐轮投影和分片收据。

## 删除的实际对象与分配

| 测量 100,000 组 | 双键 | 两次单键 |
|---|---:|---:|
| Rust alloc 次 / 请求 B | 600,000 / 36,800,000 | 0 / 0 |
| alloc_zeroed 次 / B | 0 / 0 | 0 / 0 |
| realloc 次 / 原请求 B / 新请求 B | 0 / 0 / 0 | 0 / 0 / 0 |
| free 次 / 退回请求 B | 1,000,000 / 52,800,000 | 400,000 / 16,000,000 |
| 净已请求空间变化 | −16,000,000 B | −16,000,000 B |

每组双键分配直方图为 3×16 B、1×48 B、1×112 B、1×160 B。与服务复制两键、输入 Vec、批次项、分片数组及暂存删除记录的源码结构相符。未做分配调用栈归属。所有这些请求均在完成组调用时归还，另外退回旧键和值共 160 B/组。热身也计入时，两路径都净释放 16,655,360 B 的已拥有键值分配量。预填净请求为该键值量加 19,137,536 B 表内存。

Vec 主面板实际观测 resident_len=0 和分配归还，没有为普通 Vec 增加 Drop 计数。另用 `repr(transparent)` 的同布局拥有类型直接在析构计数。全部删除后，双键看见 416,384 次键 Drop，其中 208,192 是传入查询键，另有 208,192 次值 Drop。单键诊断两类各 208,192 次。两类实际构造数与析构数相等，记录大小仍为 72 B。该直接析构组只作语义见证。

默认 hold 五对、关闭计数的双键／双单删 CPU/op 比中位 **1.089×**，范围 0.916–1.158，绝对 CPU 中位分别 238.66 与 222.89 ns/组。逐对差中位 +19.9 ns，包含逆转。这个短样本不能把每次小分配换算为固定 CPU 成本。二者默认静置 PSS 的配对差中位 −9 KiB，范围 −19～+23 KiB。

## 释放表、释放分配器页和保持进程存活

单位 KiB，关闭计数独立进程的 PSS 中位数。立即、静置 200 ms、1 s 在同一进程取样。

| 路径／政策 | 删除结束 | 立即 | 200 ms | 1 s | 1 s 原始表 B |
|---|---:|---:|---:|---:|---:|
| 双键／保持 | 42,483 | 42,483 | 42,482 | 42,482 | 19,137,536 |
| 双单键／保持 | 42,489 | 42,489 | 42,484 | 42,484 | 19,137,536 |
| 双键／shrink | 42,478 | 23,836 | 23,836 | 23,836 | 0 |
| 双单键／shrink | 42,480 | 963 | 963 | 963 | 0 |
| 双键／trim | 42,494 | 19,774 | 19,774 | 19,774 | 19,137,536 |
| 双单键／trim | 42,501 | 19,769 | 19,769 | 19,769 | 19,137,536 |
| 双键／完整 drop，继续存活 | 42,484 | 23,832 | 23,832 | 23,832 | 0 |
| 双单键／完整 drop，继续存活 | 42,474 | 954 | 954 | 954 | 0 |
| 双键／shrink 后 trim | 42,506 | 834 | 834 | 834 | 0 |
| 双单键／shrink 后 trim | 42,480 | 809 | 809 | 809 | 0 |

shrink 时 Rust 精确归还表分配，drop 还归还 8,192 B shard Box。shrink 的双键和双单删差异是实际正式收据，而非将计数器当内存。立即到 1 s 两组的 hblkhd 都为零；双键 arena／fordblks 仍为 **23,740,416／23,720,160 B**，双单键中位仅 **208,896／188,880 B**。shrink 五对 PSS 差中位 22,873 KiB，范围 291～23,167 KiB，出现小差反例。drop 也观察到类似保留。另臂 shrink 后立即 trim，双键 PSS 可回到 834 KiB，即使 glibc arena／fordblks 仍为 23,343,104／23,322,848 B。由此可区分实际虚拟 arena 保留和物理页退还；这些测量未识别 glibc 的具体碎片或 top-chunk 行为。各策略的 arena、fordblks、hblkhd、uordblks、RSS 以及即刻与静置收据见 [相位对照](evidence/arena-phases.csv)。

双键路径独立干预计时 CPU 中位 shrink 4.50 ms、trim 3.82 ms、drop 3.52 ms、shrink+trim 4.05 ms。它们是删空后一次性原生干预的成本，没有进入正常删除 CPU/op。默认 hold 的相近空库内存排除了把 36.8 MB 累计临时分配解释成同等驻留内存。保留 F 的显式 shrink 入口，未发现依据将 shrink 或全局 glibc trim 加进每条删除。没有重复复填或长时间退页测试，不能从这里推断反复增长、其它分配器、竞品布局、物理内存压力下的策略或 #82 的跨服务差额。

## 复现

以下操作在新的临时目录运行。容器需 Rust 1.100.0、Python 3、glibc、gcc、binutils 和锁定 Cargo 缓存。环境缺缓存可先在基线归档上 cargo fetch --locked。

~~~powershell
$box='nazo-c78-core'
$here='research/del-lifecycle/native'
$archive=Join-Path ([IO.Path]::GetTempPath()) 'nazo-del-726dd6b3.tar'
git archive --output="$archive" 726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63
docker exec $box mkdir -p /tmp/del-lifecycle-21101
docker cp "$archive" ($box+':/tmp/del-lifecycle-21101/base.tar')
foreach ($f in @('probe.rs','instrument.py','build.sh','run.py','run.sh')) {
    docker cp "$here/$f" ($box+':/tmp/del-lifecycle-21101/'+$f)
}
docker exec $box taskset -c 0,1 bash /tmp/del-lifecycle-21101/build.sh
docker exec $box taskset -c 1 bash /tmp/del-lifecycle-21101/run.sh
~~~

[实际 ELF、计划、全部逐轮摘要和源码身份](evidence)。当前生产树未修改。
