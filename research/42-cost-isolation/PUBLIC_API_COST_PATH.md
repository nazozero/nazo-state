# 公开 API 的 tx2 到底执行了什么

**核实了删除；没有从删除推出吞吐。** 实测公开 Nazo `i64` 事务确实进入 tiny 的惰性时钟代码。两个预填、永久键的成功路径跳过两个可能的取时点。baseline 在判定两个 record 之前必取一次 `CLOCK_MONOTONIC`。因此“公开压测没有用到修改”可以排除。公开 tx2 的吞吐配对比仍只有 1.010 [0.845, 1.112]，CPU/op 0.996 [0.886, 1.222]；普通 mixed50 的吞吐 0.965、CPU/op 1.055。这里的区间是五次配对的范围，不是置信区间。静态审查不把波动归因于某一种更小的值、锁冲突、分配器或代码布局。完整结果见[公开 API 数值复核](PUBLIC_API_REVIEW.md)。

## 成功事务的共同工作与实验差异

两套驱动都实际调用原生 `Store::transaction`。每次以两个 16 B 键进行哈希、重复键检查、分片排序、去重和表查找；按全局分片顺序取一把或两把 write guard。两个现存记录分别在持有全部 guard 时用各自的新值替换，最后释放 guard。原生 `before_publish` 是立即成功的闭包，没有 WAL、Postcard、发送、后台线程或确认等待。两种值均为内联值，没有每次新建 value Vec；只做 Put 且键均已预填，无新增桶、移除记录或 `retired_records` 的堆分配。遇到慢锁可以等待；这些运行没有记录每次等待量。

`Vec::with_capacity(2)` 存取去重分片的 write guard，保留在两组实现中。在两份公开 ELF 的 `store.rs:463` 均确认成功事务先调用 `malloc(32)`：baseline 的调用地址 `0x9cb7b`，tiny `0x9cb7d`；对应的 ELF 动态重定位均指向 `malloc@GLIBC_2.2.5`。32 是本次 x86_64 构建的请求字节数，不是 allocator 的实际占用，更不是每次向 OS 申请 32 字节。这里能具体指出另一项保留成本，但没有证据说它遮蔽了时钟收益，也没有据此改变锁容器。

| 维度 | 原生同进程控制 | 不变的公开验收 |
|---|---|---|
| 数据与回调 | `Store<[u8;16],[u64;8]>`；取旧值各自第一个 word，重建两个 64 B 校验载荷（旋转、加、异或、乘），返回旧计数器组合。调用端旋转/乘法 fold。 | `Store<[u8;16],i64>`；读取两个整数、+1/−1，写回并返回第一个新值。调用端累加 checksum。`--payload 64` 不是事务值宽。 |
| 键选择与争用 | 16,384 个键；预生成请求计划。每个 worker 仅访问自己区间内固定的偶数/奇数键对；不同 worker 的键不重合，但仍可能争用同一分片。 | 65,536 个键；每 worker 在线 PRNG 在全域选 `i`，对 `[i,(i+1)%keys]` 转账；相邻键对可以部分交叠，跨 worker 可触及同一键或分片。源码也推进选择读/写的 RNG，Tx2 回调不用该位。没有测实际冲突次数。 |
| 验证与计时 | 固定操作数；按 phase 核对完整 64 B 状态。无每次计时；实际锁、table 和回调都运行。 | 每成功事务另更新 worker 自有的 `delta[i]`、`delta[next]` 两个余额槽及计数；账本和 histogram 在循环前分配。每 64 次在循环顶检查结束时钟；独立 latency pass 在 API 前后取时并记桶，throughput pass 不逐次计时。最终 oracle 转 i64 为字节发生在测量窗口外。 |
| 布局/执行环境 | 同 ELF、同 PID；A/B/C 克隆同一个 `RandomState` 并核对实际 shard/bucket/capacity。1 或 4 个 worker 各自固定 vCPU。 | 每轮独立进程、自建 `RandomState`；请求 seed 不固定 shard/bucket 或堆地址。4 worker 共享 0–3 CPU 允许集，不固定各人位置。 | 

源码依据：[原生键/值/调度驱动](transaction-clock-control/src/main.rs)（`value`、`Engine::tx2`、`execute`、布局核对）、[公开 Worker](../../acceptance/closed/engines.rs)（`Nazo::new`、`NazoWorker::apply`、`snapshot`）、[公开计时循环](../../acceptance/closed/main.rs)（`phase`）、[基线 Store](../../src/store.rs)（`transaction`、`transact`）、[固定计划](acceptance-control/results/fixed-80/PLAN.json)。两组不仅改变了值宽；即使 i64 没有 64 B 构造，孤立事实也不能预测两种窗口的净差。

## 对实测可执行文件的静态检查

使用既有 ELF 的 SHA-256、`nm -S -C`、`objdump -d/-R`、`addr2line -i -f -C`，没有重新编译、计时或启动工作负载。Rust 1.100.0，release、thin LTO、单 codegen-unit、保留 DWARF。重新计算了 ELF、两份 `store.rs` 与核心验收文件的 SHA，吻合[完整构建清单](acceptance-control/BUILD.json)。

| 身份 | ELF 字节数 | ELF SHA-256 |
|---|---:|---|
| `af3f425c13d345e168eddb91dec60ee53baee237` | 32,145,360 | `e51d39388704843ce70b7208358a52fd5f5003072d0095cec52aca1c9a9dba98` |
| `352140a095a9ea7e0bea85356b6a6bca3704480e` | 32,147,648 | `de3bc443d10704f831b5d4274ba6ce9e2fcb504e88ec30e2c5de8de189af5ca3` |

这里的地址为 ELF 内静态虚拟地址，不是某次进程运行中的 ASLR 地址。`Nazo` 的 `phase` worker 在两份 ELF 均从 `0x9be00` 开始；`NazoWorker::apply` 和 `Store<[u8;16],i64>::transact<2>` 内联其中，不能因为没有独立符号推断没走事务。

| 路径 | 调用点与分支证据 |
|---|---|
| baseline | `0x9ccd0` 调 `Timespec::now` (`0x1e4ed0`)，参数 clock id = 1。DWARF 链 `store.rs:471` 的 `Store<[u8;16],i64>::transact<2>` → `store.rs:439` → `NazoWorker::apply` 的 `engines.rs:97` → `main.rs:200`。已取全部 guard，在判断第一个记录是否有 deadline 之前取时。 |
| tiny 第一个键 | `0x9cf0b` 可调 `Timespec::now` (`0x1e4f50`)，但 `0x9ceed` 比较该记录的可选 deadline 判别值，`0x9cef5` 在 None 时跳到 `0x9cfc8`，略过时钟。 |
| tiny 第二个键 | `0x9d2ec` 比较第二个 deadline，`0x9d2f0` 在 None 时跳到 `0x9d32d`，略过 `0x9d315` 时钟。即使该键有 TTL，`0x9d2f7`/`0x9d2fa` 仅在共享 snapshot 尚空时跳向调用；以此前样本作比较的路径不再取时。 |

两个 tiny 调用都由 DWARF 还原为 `Option::get_or_insert_with(Instant::now)` → `Record<[u8;16],i64>::at`（`store.rs:84`）→ 同一 `transact<2>` → 同一 `engines.rs:97`。两个静态 call site 是两键展开后的候选取时位置，不是说一次事务取时两次。本结论针对 Store 的观察时钟，不能理解为公开驱动不再读钟。另一个[动态实际计数控制](transaction-clock-count/)得到无 TTL 的 10,000 次事务由 10,000 次取时降为 0；该诊断是不同 ELF，不能充作本公开 ELF 的动态跟踪。

## mixed50 与剩余因果边界

公开 mixed50 在 `Store<[u8;16],Vec<u8>>` 上借用读取并核对 fingerprint，或 `s.insert(k, d.value(i, version).to_vec())`：写入时确实要为 64 B 值新分配并复制、释放被替换的旧 Vec。写端总选 version one；重复写相同内容仍执行该工作。这条路径在 baseline/tiny 源码一致，不进入 `transaction`，不因 tiny 直接添加/删除时钟、guard、队列或 value 拷贝。它和 tx2 的内联 i64 不应混计。二者的 Nazo worker 符号整体大小分别为 12,022 和 12,147 B；不同代码布局是可观察到的事实，不是 3.5% 吞吐中位劣化的因果证明。

**能够关掉一个错误解释，不等于找到了动态主因。** 公开 tx2 中删除这一次时钟已落实；现有证据没有在固定 payload、键重叠、哈希拓扑、worker 放置、循环记账和机器码布局其余相同的条件下做逐因子切换，也没有按事务记录锁等待、分配器耗时、cache miss 或调度迁移。不能从这些差异给出各因素贡献百分比，不能拿 mixed50 的回退反推隐藏的 transaction/WAL 成本。采用决定仍由完整公开结果约束：保留研究补丁，不晋级。
