# Round 7：实际 release ELF 的独立代码生成核验

结论：此 ELF 中，candidate 的**每个未到期 shard** 路径只读取一次 expiry gate 并比较、跳过；它不获取 shard 的读锁，也不执行 shard 锁字的原子读改写。Baseline 与 tx 对照仍执行读锁获取、检查原生 deadline、读锁释放。到期的 candidate 路径仍获取写锁，并在锁内复查 gate 和扫描精确 deadline。这个结论限于下面绑定的实际机器码，不是性能归因。

审查由非实现作者、非 harness 作者完成。没有重新编译、运行 benchmark、运行测试或采集性能计数器。完整反汇编留在临时目录；可重放的符号、地址、局部指令和输入摘要保存在 [CODEGEN.json](CODEGEN.json)。

## 固定产物

| 项目 | 实际读取值 |
|---|---|
| 文件 | `research/42-baseline-round7/bench/target/release/nazo-round7-bench` |
| SHA-256 | `6ed35c576e97cf6ebf1fb423a3c3922f23085e733baea50539f90c402bfce17e` |
| 大小 | 20,582,192 bytes |
| 格式 | ELF64，x86-64 little-endian，PIE |
| Build ID | `b7dedce0fad3d7e987b8d527d5a8ff5588d35077` |
| ELF `.comment` | `rustc version 1.100.0 (0ef1bc386 2026-11-09)`；`Linker: LLD 23.1.5` |
| 核验工具 | GNU `nm` / `objdump`，Debian Binutils 2.44 |

JSON 中同时记录审查时的 checkout HEAD 和相关源文件 SHA-256。它们识别本次观察到的 checkout；单靠源文件摘要不能证明编译输入，编译来源应与作者的 build / measurement receipt 对齐。审查前后均核对 ELF SHA-256 未改变。

## Sweep 的实际分支

三个符号均为 `Store<u64, u64, BuildHasherDefault<DefaultHasher>> as Native<u64>>::sweep_all` 的具体实例。

| 后端 | 符号起址 | 未到期路径关键指令 | 到期路径写锁 |
|---|---|---|---|
| Baseline | `0x228fe0` | `0x2290b4`：`lock cmpxchg` 读锁获取；`0x2290bc`：原生 Option deadline 检查；`0x229047`：`lock xadd` 读锁释放 | `0x22910d`：`lock cmpxchg` |
| tx | `0x22b260` | `0x22b334`：`lock cmpxchg` 读锁获取；`0x22b33c`：原生 Option deadline 检查；`0x22b2c7`：`lock xadd` 读锁释放 | `0x22b38d`：`lock cmpxchg` |
| candidate | `0x22d540` | `0x22d64c`：gate `mov`；`0x22d651`：`cmp`；`0x22d654`：`ja` 回到下一个 shard | `0x22d660`：`lock cmpxchg` |

candidate 的具体决策片段如下。`%r13` 为本次 sweep 的编码时间；gate 大于该值时直接回到循环。循环还执行 shard 索引、数量和数组基址访问；“一次 gate 读取”不表示整个循环只有一次内存读取。

```asm
22d64c: mov    0x28(%rbp,%rdi,1),%rax
22d651: cmp    %r13,%rax
22d654: ja     22d620
22d656: add    %rdi,%rbp
22d659: xor    %eax,%eax
22d65b: mov    $0x8,%ecx
22d660: lock cmpxchg %rcx,0x0(%rbp)
```

candidate 的整个 sweep 符号内没有 `lock_shared_slow` 调用；Baseline 的 `0x2290a5`、tx 的 `0x22b325` 则调用该读锁慢路径。candidate 未到期分支同时绕过了写锁、记录读取和表扫描。

到期分支在 `0x22d660` 获取写锁，必要时于 `0x22d68f` 调用 `lock_exclusive_slow`，再于 `0x22d668` 读取 gate 复查。它保留原生 deadline 比较（例如 `0x22d766`）及表扫描。`0x22dbd0` 发布修复后的 gate，`0x22dbe2` 释放写锁。这里 Acquire / Release 的标量 load / store 在该 x86-64 产物中编译为普通 `mov`；不能将这一机器指令事实外推到其他架构。

## 被计时调用确实进入以上符号

实际 `native_run` 中保留了以下直接调用；候选 latency 调用前后可见逐操作时钟，throughput 循环位于整段计时区间内，返回的 removed / examined 继续进入断言和计数。不是仅核验了一个没有被调用的辅助函数。

| 后端 | 无到期 warmup 调用 | 无到期 latency 循环调用 | 无到期 throughput 循环调用 | sparse closure 调用 | dense closure 调用 |
|---|---|---|---|---|---|
| Baseline | `0x1c46bb` | `0x1c4829` | `0x1c48fb` | `0x21b95f` | `0x21ba93` |
| tx | `0x1ab9fb` | `0x1abb69` | `0x1abc3b` | `0x219a0f` | `0x219b43` |
| candidate | `0x1dd32b` | `0x1dd499` | `0x1dd56b` | `0x21dc7f` | `0x21ddb3` |

candidate 的逐操作时钟调用锚点为 `0x1dd47e` / `0x1dd4c9`；throughput 循环 sweep 调用位于 `0x1dd56b`，计时结束的时钟调用位于 `0x1dd59d`。JSON 保留所有 sweep call-site 的实际目标符号。

## 保留的成本与证据边界

- **整个 sweep 仍有一次原子读改写。** candidate 的 `0x22d562`、Baseline 的 `0x229002`、tx 的 `0x22b282` 均为 sweep cursor 的 `lock xadd`。这里只消除了未到期 shard 的读锁操作。
- candidate 仍读时钟（`0x22d56d`），并新增 origin 相减（`0x22d5af`）、纳秒编码与饱和检查（例如 `0x22d5cc`）。本审查不把这些指令视为免费。
- 到期 shard 仍支付写锁、精确记录扫描、删除和回收成本。此改动没有变成 TTL 索引，也没有消除 due shard 内的 resident 扫描。
- 普通读取被内联进较大的 workload 函数，本次没有建立可独立重放的完整机器码等价证明。因此不声明 ordinary read 指令相同、成本相同或零退化。
- 这里具体核验的是 `u64 / u64` sweep 实例。任意原生 Value 的生命周期保证应依据源码及语义测试；不能由这个标量实例替代证明。
- 没有从指令外形推导 PMU、cycles、缓存一致性流量、CPU 时间、吞吐、RSS / PSS 或尾延迟。这些必须由独立的等价语义测量支持。

## 随后的普通 read 定位

同一 ELF 的后续只读调查已另行完成，见 [ORDINARY_READ_CODEGEN.md](ORDINARY_READ_CODEGEN.md)。它通过实际 call-site 和 DWARF 分离了被计时的 native u64/u64 普通 read action，收窄了上面记录的最初调查边界；没有重编译或重测。正常 action 的指令结构相同，外围布局仍有差异，整体成本与回退原因尚未证明。原 sweep 锚点、摘要与结论保持不变。
