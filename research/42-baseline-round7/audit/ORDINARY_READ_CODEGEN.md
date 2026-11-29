# 普通 native read：实际计时路径的独立代码生成审查

## 结论

**本次成功分离了实际被计时的 `native / read / u64→u64` 路径。** Baseline、tx-only、candidate 的 read action 各为 404 bytes / 118 条反汇编指令。保留寄存器、常量、字段偏移及真实外部调用目标，仅将函数内跳转与 PC 相对地址归一化后，唯一差异是冷 bounds-panic 分支所引用的源码位置。普通读取的 hash、guard、查找、TTL 分支、value 访问和 unlock 具有相同的指令结构；candidate 没有在这个路径增加 expiry gate 或 origin 访问。

这比此前 sweep 审查中的“未独立定位 ordinary read”多了一项有限证据，**仍不等于整体执行成本相等，也没有解释已保留的性能回退**。上层调用者确有不同栈布局、代码位置；本审查不从这些静态差别推导 cycles、缓存行为或回退原因，不将不利运行归为 guest noise。

仅读取已有 ELF、源码和 debug 信息；没有编译、测试、运行 benchmark、添加 harness 或修改测量源。机器可读锚点与复查命令见 [ORDINARY_READ_CODEGEN.json](ORDINARY_READ_CODEGEN.json)。完整反汇编留在 `/tmp/nazo-round7-codegen-review/`，不提交。

## 固定产物与范围

- ELF：`research/42-baseline-round7/bench/target/release/nazo-round7-bench`。
- SHA-256：`6ed35c576e97cf6ebf1fb423a3c3922f23085e733baea50539f90c402bfce17e`，审查前后不变。
- Build ID：`b7dedce0fad3d7e987b8d527d5a8ff5588d35077`；ELF `.comment` 记录 `rustc version 1.100.0 (0ef1bc386 2026-11-09)`。
- 实例：`Store<u64, u64, BuildHasherDefault<DefaultHasher>>`，native 单线程、普通已存在键、不带 TTL；适用于本轮该同一 monomorphization 的不同 keys/shards 参数。
- 工具：已有 `nm -S -C`、GNU `objdump` 及 `addr2line -f -C -i`。没有把别的 P/Q ELF 或 mainbench 部署 ELF 当作该产物。

## 从计时循环追到真实 action

Store 方法虽然被内联，编译器仍保留了可独立定位的 `native_case<..., 0>::{closure#0}`。普通 read 与 live-TTL read 的相同 action 被折叠到这个函数；**不能仅凭 closure 名字认定每个调用都属于普通 read**。本次用 `addr2line` 的 inlining stack 区分了 `native_case<..., 0>` 与 `<..., 2>`，以下均是 W=0 普通 read。

| 后端 | read action 范围（末址不含） | warmup 调用 | latency 循环调用 | throughput 循环调用 |
|---|---|---|---|---|
| Baseline | `0x219c60–0x219df4` | `0x1c97e2` | `0x1c9936` | `0x1c9de2` |
| tx-only | `0x217a40–0x217bd4` | `0x1b0b22` | `0x1b0c76` | `0x1b1122` |
| candidate | `0x21bbb0–0x21bd44` | `0x1e2452` | `0x1e25a6` | `0x1e2a52` |

DWARF 将 warmup 调用定位到 `native_case` 的 warmup，另两类调用定位到 `timed` 内的 `action(k)` 和普通 read 分支。实际计时区间也可沿控制流核对：Baseline phase clock 位于 `0x1c98ab`，依据 latency 标志分流，throughput 循环之后到 `0x1c9dff` 读取结束时钟；candidate 对应 `0x1e251b`、`0x1e2a6f`。latency 分支则在每次 action 前后读时钟，不能将它误称为无逐操作时钟的 throughput pass。

普通 throughput 回边内三者均是十条指令：读取 trace key，准备 shard-base/count 参数，调用 read action，将返回值经 black_box 栈槽加入 checksum，推进索引并分支。Baseline 范围为 `0x1c9dd0–0x1c9dfa`，tx-only 为 `0x1b1110–0x1b113a`，candidate 为 `0x1e2a40–0x1e2a6a`。返回值没有被删除，查询也不是未使用的旁路调用。

## 完整 read action 的共同机制

下表 offset 相对各自 read action 起址；三者的寄存器和这些字段位移一致。

| 步骤 | 共同 offset / 指令事实 | 本次能得出的结论 |
|---|---|---|
| 新 query hash | `+0x14` 调用同一个 `hash_one::<&u64>`，实际目标 `0x2174f0` | 每次使用输入 trace key 做真实 hash；没有以 PreparedRead 或预制 hash 替代普通读取。 |
| shard 选择 | hash 高位右移 32、与 shard mask 相与；`+0x31` 左移 7 | 同一分片算法；实际 shard stride 为 128 bytes。 |
| read guard | `+0x5e`：`lock cmpxchg`；需要时均调用 `lock_shared_slow` 的 `0x223260` | 同一个 reader-count admission 机制仍在。 |
| table probe | `+0x6c/+0x70` 读取 ctrl pointer / bucket mask，`+0x8f` SIMD group load | 同样的 fingerprint/probe 链路及相同字段偏移。 |
| 完整 key 判等 | `+0xb6`：`cmp %r14,-0x20(%rax,%rdi,8)` | 真正比较完整 u64 key；没有添加 resident full-hash prefilter，也没有只凭 tag 命中。 |
| TTL 分支 | `+0xed` 读取 deadline nanos，`+0xf4` 在 `0xffffffff` 时跳过时钟 | None 的普通 read 不调用时间函数；有限 TTL 才于 `+0xff` 调用同一个 `Timespec::now` 并精确比较。 |
| callback / value | `+0x121`：`mov -0x18(%r14),%rax` | 读取命中值并实现该 workload 的 `*v.unwrap()`；并非固定 checksum。 |
| guard release | `+0x12c`：`lock xadd`；需要时共同调用 `unlock_shared_slow` 的 `0x2236f0` | 返回前仍释放 shard read guard。 |

共同 hash helper 为 `0x2174f0–0x217652`。其 `0x217546` 保存实际 key，`0x217555` 指定 8 bytes，`0x21755a` 调用实际 `DefaultHasher::write` 的 `0x227200`，随后保留完整混合/结束计算。三个 read action 调用的是同一个 helper，不是三个仅名称相似的 hash 实现。

依据 bucket 寻址与读操作，这个 u64/u64 实例具有相同的 40-byte Record stride；相对 record 起点的 key/value/deadline-seconds/deadline-nanos 偏移分别为 8/16/24/32。每 shard 的 lock 位于 +0，ctrl pointer 位于 +8，bucket mask 位于 +16。candidate 的原子 expiry gate 和 Store origin 都没有出现在 read action 的访问中。以上是该实际实例的布局证据，不是 Rust 对任意 K/V 布局的承诺。

## 严格比对与仍存在的差别

归一化没有删除任何一般指令、寄存器、常量或字段位移；函数内分支变成 `SELF+offset`，PC 相对数据访问保留其已解析的绝对目标。真实外部 call 目标保留。三份 118 条记录中，117 条归一化记录逐条一致，其共同摘要为：

```text
0f287dbc0552c2c95c18dbef14030c84c799ed5727cd830dab5330f7953dd829
```

唯一不同的是 `+0x154` 的 bounds-panic location pointer：Baseline `0x2760b0`、tx-only `0x275fc0`、candidate `0x275e80`。原始差别保存在 JSON；没有为了声明等价把它抹掉。这条分支由 shard count 为零的保护分支进入，当前有效 workload 使用非零 shard count。

另一方面，完整程序不是 byte-identical，且外围差别确实存在：

| 项目 | Baseline / tx-only | candidate |
|---|---:|---:|
| `native_run` 预留栈帧 | `0x2a8` bytes | `0x2c8` bytes |
| throughput checksum 栈槽 | `%rsp+0x40` | `%rsp+0x20` |
| read action 起址 mod 64 | Baseline 32；tx 0 | 48 |
| throughput loop 起址 mod 64 | 16 | 0 |

latency wrapper 的 store 参数、samples 和时钟临时槽也有相应栈位置差别。这里的栈帧大小涵盖巨大 `native_run` 中的多种 workload，不是普通 read 每次多分配 32 bytes，更不是 heap allocation。相同指令结构也不保证相同 heap 地址、cache/TLB 状态、代码布局效应或真实执行时间。本次没有证据把上述任意一项指定为回退原因。

## 对当前结果的影响

此次调查排除了一个更窄的猜测：**在这个已执行的普通 native read action 中，没有发现新 gate/origin 读取、额外锁操作、额外 hash、额外 key 比较或 record stride 增长。** 可以据此陈述受限的机器码结构一致，不能把结论扩展为整个 `native_run`、任意 K/V、完整生命周期或四 worker byte read 等价。

Baseline 34.987 ns/op、candidate 38.982 ns/op 的 native read 中位数及其他不利观察仍保留；这里没有重新测量，也没有解释或推翻它们。完整目标仍未通过，维持 draft。静态调查已把“是否直接给普通 native read 增加了可见操作”收窄，但当前证据不足以继续提出一个有依据的 read 快路径改动；不因指令数量相同就创造新算法或重开宽泛矩阵。后续若要归因，必须围绕这个仍未解释的差异取得合适的动态证据，同时继续保留 #35 的硬件准入边界。
