# 正式 ELF 的 F7 / Nazo 普通读写静态审查

## 结论与适用范围

**不能把正式 ELF 中 F7 与候选的普通读写完整路径视为相同机器码。** 独立的 `insert` → `mutate` 函数在正常路径上具有相同的地址归一化指令和实际调用目标；但 `read`、`mixed50` 的 read 分支及 overwrite 的调用包装都内联进不同的 worker 符号，实际机器码存在寄存器分配、栈访存和分支布局差异。源码只修改事务退休存储，不足以推出其他 workload 的完整执行机器码不变。

这项静态审查缩小了归因范围，**没有确定四 worker 回退的因果或份额**。它不把真实的 CPU/op、P99.9 不利观察归为噪声，也不把一次额外栈 load、不同代码地址或函数大小换算为延迟倍率。正式 primary 的数值与资格以 [PRIMARY_RESULTS.md](PRIMARY_RESULTS.md) 和 [PRIMARY_NUMERIC_REVIEW.json](PRIMARY_NUMERIC_REVIEW.json) 为准：`changing_write / 4` 与 `mixed50 / 4` 对 F7 的 CPU/op、P99.9 三轮均更高，仍然是当前完整实现的采用限制。

本次没有执行 benchmark、重编译、补测、修改引擎或 harness。解析和反汇编均限制在 CPU 8。只提取四个相关符号，共 26,641 个代码字节；没有保存整个 ELF 的反汇编。

## 身份与可重放方法

| 项目 | 固定身份 |
|---|---|
| 实际正式 ELF | `/tmp/nazo42-r8-external-target/release/nazo-complete-r8-bench` |
| ELF SHA-256 | `eecf462bc55ace653be0c1639999e5ba80f1b20a8686bb4d5ca05bec9e1587b4` |
| ELF 大小 / GNU Build ID | 34,074,488 bytes / `b69108732cabde5bd1af9437b8c79e6f17f61f18` |
| F7 Store 源码 SHA-256 | `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9` |
| 候选 Store 源码 SHA-256 | `7ecb5f31a1a41a1d499376f44565f7d2b3cb8e3f1e8e39b1e11be01259f00aae` |
| 工具 | GNU Binutils 2.44：`nm`、`objdump`、`addr2line`、`readelf` |

[compare_formal_elf.py](compare_formal_elf.py) 会先校验上述 ELF hash，以及 [build-final.json](../bench/build-final.json) 中全部源码输入的 hash，再读取指定地址。复现命令如下；脚本本身也调用 `sched_setaffinity({8})`。

```bash
taskset -c 8 python3 research/42-complete-engine-round8/audit/compare_formal_elf.py
```

完整符号名称、地址、大小、代码字节 SHA、逐项调用目标、动态重定位、panic Location 解码、提取命令及工件 hash 均在 [elf-static/comparison.json](elf-static/comparison.json)。原地址、每条指令的机器码字节和原始数值操作数保存在四份 `*.raw.tsv`；`*.normalized.tsv` 单独保存归一化结果。省略的只是 `objdump` 重复显示的尖括号符号标签，数值操作数和指令字节未省略。相关源码归属以 [dwarf_focus.txt](elf-static/dwarf_focus.txt) 的实际 DWARF inline stacks 和控制流共同核对。

### 归一化没有抹去的内容

归一化只做两类位置解析：本符号内的直接分支目标变为 `SELF+字节偏移`；RIP 相对地址变为精确的链接时目标地址，按 64 位地址回绕。外部直接调用仍保留实际目标地址，间接调用仍保留实际 GOT cell 地址，并另读 ELF relocation 确认 callee。

**寄存器、栈槽、结构偏移、立即数、opcode、指令长度、顺序、nop、间接调用形式、真实 callee 和 panic 元数据地址全部保留。** 没有做寄存器重命名、basic-block 重排、短跳转与长跳转等同化、callee 名称替换或 panic 位置合并。原始 bytes 还可核对编码和布局；归一化相同不等于代码地址、布局或运行状态相同。

## 1. 独立 overwrite `mutate`：正常路径相同，完整原字节不同

| 符号 | 原始地址 | 大小 | 静态指令数 |
|---|---:|---:|---:|
| F7 `Store<[u8;16], Vec<u8>>::mutate::<insert…>` | `0x18e960` | `0x5cd` = 1,485 bytes | 384 |
| Nazo `Store<[u8;16], Vec<u8>>::mutate::<insert…>` | `0x1901d0` | `0x5cd` = 1,485 bytes | 384 |

证据：[F7 原始指令](elf-static/f7_insert_mutate.raw.tsv)、[Nazo 原始指令](elf-static/nazo_insert_mutate.raw.tsv)、[F7 归一化](elf-static/f7_insert_mutate.normalized.tsv)、[Nazo 归一化](elf-static/nazo_insert_mutate.normalized.tsv)。

两个函数逐条具有相同偏移和指令长度。**27 条指令的原始 bytes 不同**，包括不同函数地址形成的 PC 相对 displacement。严格按上述方法处理后，**379 / 384 条指令相同，5 条仍不同**。这 5 条都加载 panic 的 `Location`，并没有被归一化隐藏：

| 函数内偏移 | F7 指令地址 → Location | Nazo 指令地址 → Location | 解码出的源码行 : 列 |
|---|---|---|---|
| `+0x442` | `0x18eda2` → `0x229670` | `0x190612` → `0x229868` | `351 : 29`，`unreachable!` |
| `+0x4d1` | `0x18ee31` → `0x229658` | `0x1906a1` → `0x229850` | `339 : 65`，bucket unwrap |
| `+0x4e0` | `0x18ee40` → `0x229640` | `0x1906b0` → `0x229838` | `336 : 22`，shard bounds |
| `+0x4f1` | `0x18ee51` → `0x229688` | `0x1906c1` → `0x229880` | `355 : 69`，bucket mut unwrap |
| `+0x500` | `0x18ee60` → `0x229d10` | `0x1906d0` → `0x229db8` | `374 : 75`，remove bucket unwrap |

每一对的行列相同，但文件字符串不同：F7 为 `src/../../audit/control_store.rs`，候选为完整路径下的 `src/store.rs`。对应 GOT 目标实际为 `core::panicking::panic`、`core::option::unwrap_failed` 或 `core::panicking::panic_bounds_check`。正常且不触发这些错误条件的 overwrite 不执行这 5 个 Location load。

实际 callee 也核对了地址，不能只凭函数名相似判断：

| 工作 | 两者实际使用的相同目标 |
|---|---|
| 16-byte key 的 `RandomState::hash_one` | `0x1ab1a0` |
| write-lock contended path | `0x1cb260` |
| write unlock slow path | `0x1cba10` |
| `Timespec::now`，仅记录带 deadline 时的 live 检查分支 | `0x1fb660` |
| `free` | GOT `0x22ce88`，`R_X86_64_GLOB_DAT` → `free` |
| table reserve/rehash | **同一个** `0x18cc50`；符号显示为 F7 monomorphization |
| table find-insert index | `0x1cd4f0` |

因此，这个 ELF 没有显示候选在普通 `mutate` 正常路径新增 hash、table probe、allocation、锁操作或同步步骤。**这只覆盖该 callee，不覆盖从计时入口到调用、返回、析构和计数的全部执行路径。** 两者独立的原始代码字节 hash 仍不同，报告不会称为字节相同。

## 2. 普通 read 与 mixed50 read 的 worker 代码确有差异

正式 harness 的 `Worker::apply` 和 Store 的 `read` 都被内联。ELF 中没有可单独拿出来逐函数比较的 `F7Worker::apply`、`NazoWorker::apply` 或专用 read 函数。实际承载它们的是：

| worker 符号类型 | 原始地址 | 大小 | 静态指令数 | 函数入口的栈空间指令 |
|---|---:|---:|---:|---|
| `__rust_begin_short_backtrace::<phase<F7>::worker closure…>` | `0x1978b0` | 12,197 bytes | 2,460 | `0x1978ba: sub rsp,0x4b8` |
| `__rust_begin_short_backtrace::<phase<Nazo>::worker closure…>` | `0x19d550` | 11,474 bytes | 2,294 | `0x19d55a: sub rsp,0x488` |

这两个符号还包含其他 workload、循环、计数、延迟记录和清理。上述大小及静态条数是代码库存，**不能作为 read/write 每个操作的指令数，更不能用候选符号更小推定其更快**。[F7 原始完整 worker](elf-static/f7_worker.raw.tsv) 与 [Nazo 原始完整 worker](elf-static/nazo_worker.raw.tsv) 保留其上下文。

### read / ttl_read 的 probe

F7 read 入口 `0x198441`、候选入口 `0x19e10d` 都调用 `0x1ab1a0` 哈希，之后读锁慢路都是 `0x1cab60`，校验/消费函数都是 `0x1cffe0`。锁、64-byte record stride、控制字组匹配和完整 16-byte key 比较的基本工作相同。但实际 code generation 不同。

最直接的差异如下，原字节和邻接指令见 [F7 probe](elf-static/read_probe.f7.tsv) 与 [Nazo probe](elf-static/read_probe.nazo.tsv)：

```text
F7:
  0x19949d  66 44 0f d7 c2  pmovmskb r8d,xmm2
  0x1994a2  45 85 c0        test r8d,r8d
  0x1994a5  74 35           je 0x1994dc

Nazo:
  0x19f0b5  66 44 0f d7 c2  pmovmskb r8d,xmm2
  0x19f0ba  45 85 c0        test r8d,r8d
  0x19f0bd  4c 8b 6c 24 38  mov r13,QWORD PTR [rsp+0x38]
  0x19f0c2  74 35           je 0x19f0f9
```

Nazo 的 group-loop 回边 `0x19f116 → 0x19f0a5` 会再次经过此 load；候选 key 迭代的回边 `0x19f0f7 → 0x19f0c4` 不会。因此它是**每次控制字组检查一个额外的栈 reload**，不是每个候选 key 一次。另一方面，F7 在 read 入口有 `0x198460: mov r14,[rsp+0x48]`，候选对应入口已持有 backend 指针；不能只累计候选不利的局部指令而漏掉另一端的差异。

消费与 unlock 也不同。F7 在调用 `checked_value` 前从 `[rsp+0x38]` 读取 Data 指针，Nazo 从 `r13` 传参，二者最终调用同一 `0x1cffe0`。**因此，只比较这两处 Data 指针获取时，单组成功命中是 reload 位置移动，不能把 probe 内新出现的 load 当作整个操作净新增一次访存。** 两者都执行 `lock xadd [r14],-16` 解读锁；Nazo 在 `0x19f376` 又从 `[rsp+0x20]` 恢复 `r12`。F7 的 `je` 指向慢路、成功路径 fall through；Nazo 的 `jne` 直接跳成功出口，另有慢路跳转。完整短片段保存在 [F7 consume/unlock](elf-static/read_consume_unlock.f7.tsv) 与 [Nazo consume/unlock](elf-static/read_consume_unlock.nazo.tsv)。这都是实际访存/分支差异，而不是地址标签差异。

### mixed50 的 read 分支单独核对

没有把上一段直接外推给 mixed50。ELF 中实际的 workload jump table 位于 F7 `0x25e58` / Nazo `0x25ec4`，index 4 分别指向 `0x199287` / `0x19eeff`；原始 28-byte 表和所有 7 个分支地址保存在 `comparison.json`。其 `write` choice 在 F7 `0x199287: test dl,1` / `0x19928a: je 0x1995f0`，Nazo `0x19eeff: test dl,1` / `0x19ef02: je 0x19f14b`。两者走的是独立 read block。

在这个分支，F7 probe 起于 `0x199ae4`，Nazo 起于 `0x19f41b`。**Nazo `0x19f46c` 同样有 `4c 8b 6c 24 38: mov r13,[rsp+0x38]`，F7 对应处没有。** Nazo 外层 group 回边为 `0x19f4c5 → 0x19f454`，内层候选 key 回边为 `0x19f4a6 → 0x19f473`，所以执行频率边界相同。其 read 入口也少了 F7 `0x19960f` 的 backend 指针 reload。

相关证据：[F7 mixed entry](elf-static/mixed_read_entry.f7.tsv)、[Nazo mixed entry](elf-static/mixed_read_entry.nazo.tsv)、[F7 mixed probe](elf-static/mixed_read_probe.f7.tsv)、[Nazo mixed probe](elf-static/mixed_read_probe.nazo.tsv)。最终消费调用 F7 `0x199d84` / Nazo `0x19f85b` 都指向 `0x1cffe0`，并保留各自的寄存器传参及返回跳转差异。其后分别回到 F7 `0x19980d` / Nazo `0x19f362`，与普通 read 共用 unlock；候选在 `0x19f376` 的寄存器恢复和成功分支差异因此也覆盖 mixed read。两者解读锁慢路均调用 `0x1caff0`。

这些事实证明 mixed50 的 read 完整包装不是相同机器码，但**没有动态 probe 长度、额外 reload 的实际 stall、分支预测或锁等待样本，不能计算这些差异对 4-worker 回退的贡献**。

## 3. overwrite 包装：相同分配/拷贝/析构目标，不同寄存器和布局

`write`、`changing_write`、`mixed50` 的 write 分支汇入各自相同的包装 block。正常 64-byte、已有 key 的写路径在两者中均为：取出 16-byte key、计算版本 payload 位置、调用 allocator、复制 payload、调用上述 `mutate`、处理并析构返回的旧值。

| 工作 | F7 call site | Nazo call site | 实际目标 |
|---|---|---|---|
| 新 payload allocation | `0x199300` | `0x19ef78` | GOT `0x22ce78` → `malloc` |
| payload copy | `0x19931b` | `0x19ef93` | GOT `0x22ce98` → `memcpy` |
| publish / overwrite | `0x1997a2` | `0x19f2f6` | 各自 `mutate`：`0x18e960` / `0x1901d0` |
| 旧 payload 析构 | `0x1997c0` | `0x19f314` | GOT `0x22ce88` → `free` |

这些 call site 由原始指令和 ELF 动态重定位共同确认。没有在这一正常路径找到额外的一次 malloc、memcpy、free 或另一把锁；这不意味着 allocator 内部运行时间相同。

包装机器码仍然不同，不能将不同栈槽重命名后宣称相同：

- 新 key 存入 F7 `[rsp+0x160]`、Nazo `[rsp+0x130]`。
- malloc 返回的 payload 指针保存在 F7 `r12`、Nazo `r15`；构造 Vec 的栈槽分别为 `+0x2e0` 与 `+0x2d0` 起。
- 调用前 Store 指针读取分别是 F7 `[rsp+0x298]`、Nazo `[rsp+0x178]`。
- 正常返回的最后跳转是 F7 `0x1997d8: eb 56` 的 2-byte short jump，Nazo `0x19f32c: e9 2f 02 00 00` 的 5-byte near jump，目标属于各自不同位置的公共计数/延迟路径。

保存的 allocation/copy 片段各 34 条、150 bytes；mutate/drop 片段各 17 条，但 F7 为 112 bytes、Nazo 为 115 bytes。**这是两个已明确边界的静态片段计数，不是每个逻辑操作的动态总数**。证据：[F7 allocation/copy](elf-static/write_allocate_copy.f7.tsv)、[Nazo allocation/copy](elf-static/write_allocate_copy.nazo.tsv)、[F7 mutate/drop](elf-static/write_mutate_drop.f7.tsv)、[Nazo mutate/drop](elf-static/write_mutate_drop.nazo.tsv)。

## 可以排除什么，仍然不能归因什么

1. 可以排除“仅凭相同源码，就认定正式普通读写整条路径的机器码相同”这一判断。它与实际 worker 反汇编不符。
2. 可以把直接增加普通 overwrite `mutate` 的 hash/probe/锁/分配步骤这一解释缩小：该独立 callee 的正常路径严格归一化相同，真正不同的五处数据目标位于 panic 路径。
3. 可以确认 read / mixed-read 包装存在不同访存与分支，并确认 write 包装有不同寄存器、栈位置和代码布局。单看整符号变小，或者挑一条更少/更多的指令，都不能预测完整性能。
4. 无法从本 ELF 区分事务退休存储变化、模块/类型实例化和编译上下文各自造成多少 code-generation 差异，也无法从这些差异确定 CPU/op 或 P99.9 回退份额。没有反事实构建或同路径动态样本可用于这一归因。
5. 静态材料不含执行时的 hash seed、allocator 状态、实际 lock 冲突、调度、地址/cache 行映射或 off-CPU 等待。相同 key trace 和 hash callee 地址不保证这些运行状态相同；它们只是尚未定量控制的范围，不能作为删除三个不利重复的理由。

这里使用的是本机 formal `eecf462b…`。它与 [SOURCE_PROFILE_REVIEW.md](SOURCE_PROFILE_REVIEW.md) 的 AMD EPYC CI `2a7a7fc0…` ELF/harness 不同，也与旧 Xeon CI 不同；没有搬用 CI 的采样比例来计算本机回退，更没有把 `cpu-clock:u` 的 instruction annotation 当硬件 cycles 或动态 instruction count。

**本次结果应维持“完整读写机器码存在差异、普通 mutate 正常核心相同、回退原因未定量归属”的结论。它不解除 primary 的不利结果，也不构成吸收候选的性能证明。**

## 独立静态复核

P 另外在 CPU 8 重新读取并校验同一 ELF hash，独立核对了两个 mutate 的 384 条指令、五个 Location relocation 的文件/行列、真实 jump table 的 Mixed50 路由、两个 group/key 回边以及共享 unlock。其结论与本报告一致；复核还明确指出 Data 指针 load 的移动不能单独计作单组命中的净额外访存。该复核没有编译或运行负载。
