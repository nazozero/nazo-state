# Q8 实际 ELF 机制审查

> 历史测量身份说明：本文关于候选实现/最终被测ELF的结论绑定`77c844da8009131f89fba02628f563c28c0d0503`及原BUILD。最终交付源已撤回一行退休候选，保留24行API；新源没有另行计时。原342项计划中断于253份归档，正式census为0/38。后续范围与采用决定见[主报告](../REPORT.zh_CN.md)和[第二次中断审查](SECOND_INTERRUPTION_REVIEW.md)。


## 结论与身份

**本次实际机器码确认：Scalar 和 4KiB Inline 的 sweep 确实删除了退休 Vec 的分配、扩容和释放；Inline 还删除了旧实现真实执行的约 4KiB `memmove`/`memcpy`。** Boxed/Owned 保留退休拥有权，退休元素步幅分别从 40→16、56→32 bytes。正常返回路径仍先解锁再释放 payload。没有据此宣布完整路径性能提升。

审查者同时是 sweep 单行候选及三个定向生命周期测试的作者；这不是非作者代码审查。全篇只读实际 ELF、符号、DWARF、重定位和反汇编，没有运行 benchmark 或 smoke。

本版绑定已完成的 **最终 normal 构建**，所有符号、计时调用点、普通路径差异和正常释放锚点均已从最终 ELF 重新提取与核验：

- ELF SHA-256：`ceff10c87b6421b7b7e8558bdf0961302b60c74ee22d6e9965681d355faec043`。
- Build ID：`f58c6051b57cb7526cbf1c60cd2473f56a47cf67`。
- 编译器 `.comment`：`rustc 1.100.0 (0ef1bc386 2026-11-09)`。
- 为避免并行重建覆盖，审查使用只读副本 `/tmp/q8-elf-review/ceff10c87b64/normal.elf`。
- [BUILD.json](BUILD.json) 记录的 normal SHA 与本次读取一致，normal 为 release、无 census feature。构建前后及现有七个编译输入文件的 SHA 均一致。构建提交 `069f1841a7a08d60827a80a90cdd5db6d51b6f07` 与公开源码提交 `77c844da8009131f89fba02628f563c28c0d0503` 经 `git rev-parse` 核实共用 tree `7fe1cf71dd35a8f3a5393e63648b9f5d7a5cbb40`。
- 机器可读地址、调用和严格比较见 [ELF_REVIEW.json](ELF_REVIEW.json)，最终关键反汇编见 [FINAL_NATIVE_EXCERPTS.asm](codegen/FINAL_NATIVE_EXCERPTS.asm)。完整临时反汇编只在 `/tmp/q8-elf-review/ceff10c87b64/`，不进入 Git。
- 可重复提取脚本和完整调用内联栈见 [codegen/README.md](codegen/README.md)。该脚本重新独立提取了 8 个 sweep、32 个实际调用点和 8 组普通路径比较，与下述清单一致；它仍由候选作者编写，不构成非作者审查。

预冻结审查曾绑定 SHA `64826716a81c3c4d841252e4eafae18fec3606379e502d60c8255699ef23cc73`、Build ID `030b0f2af09751873a16001a28819a0b68e5b79c`；原清单保存在 [PREFREEZE_64826716a81c.json](codegen/PREFREEZE_64826716a81c.json)，保留其预冻结身份。最终提取确认下面的机制、函数大小与指令数结论仍成立，但地址发生变化；本文表格和摘录均已更新为最终 ELF 的实际地址。**后续若 ELF SHA 再次变化，必须再次核验绑定，不能跨二进制引用本版地址。**

## 1. 审查的是被计时的真实方法

根据 `nm -S -C`，定位到 `<OldNative<V>/NewNative<V> as Backend>::sweep`，再从实际 `run` 调用点反向核验 `addr2line -f -C -i` 的内联栈。

| 类型/后端 | 到期 sweep：latency 调用 | 到期 sweep：throughput 调用 | 实际方法起址 |
|---|---|---|---|
| Scalar F7 | `0x171db1` | `0x171fd3` | `0x1c30d0` |
| Scalar Q8 | `0x163211` | `0x163433` | `0x1c8f10` |
| Inline F7 | `0x16e2f1` | `0x16e513` | `0x1c16e0` |
| Inline Q8 | `0x15f751` | `0x15f973` | `0x1c7dd0` |

这四组的 DWARF 均对应 `main.rs:388` 的真实 `b.sweep(1)`；`metrics.rs:187` 为逐操作计时分支，`:192` 为无逐操作时钟分支。Boxed/Owned 以及 no-due phase 的全部 32 个调用点同样记录在 JSON。

这里的方法被实际调用方专门化为 `budget=1`；不能把它称为任意 shard_budget 的通用代码大小。它仍包含真实 clock、cursor RMW、expiry gate、write lock、due-shard 扫描及正常释放。

## 2. 没有析构需求时，删除的工作真实存在

| 类型 | F7 sweep 函数 bytes | Q8 sweep 函数 bytes | F7 局部栈预留 | Q8 局部栈预留 |
|---|---:|---:|---:|---:|
| Scalar | 1,749 | 919 | `0xb8` | `0x68` |
| Inline 4096 | 1,885 | 920 | `0x20a8` | `0x58` |
| Boxed 4096 | 1,874 | 1,715 | `0xb8` | `0x98` |
| Owned Vec64 | 1,898 | 2,277 | `0xc8` | `0xb8` |

局部栈预留不含函数保存寄存器的 push；函数 bytes 也不是执行指令数或 CPU 时间。

F7 Inline 的到期路径实有：

```text
0x1c1a02  mov $0x1018,%edx
0x1c1a07  call memmove
0x1c1a2c  mov $0x1020,%edi
0x1c1a31  call malloc
0x1c1a48  mov $0x1018,%edx
0x1c1a55  call memcpy
...
0x1c1c18  mov $0x1020,%ecx
0x1c1c22  call RawVecInner::reserve::do_reserve_and_handle
```

`0x1020=4,128` 是退休 Record 步幅；`0x1018=4,120` 是上述实际复制调用的长度。其后 `0x1c1a66 movq %xmm0,0x1018(%r9)` 另写 8B 尾部；不能把单个复制调用长度当作全部退休传输，也不能漏掉增长时 Vec 自己的搬运/重新分配。

Q8 Inline 的整个方法无 malloc/free/realloc/RawVec reserve/memcpy/memmove 调用。其到期循环仍使用 `0x1020` 定位 resident Record，但读取的是 deadline，随后写 control bytes、growth_left/items 等表状态；不再读取并传送 4KiB payload 到退休缓冲。Scalar 的旧 malloc/RawVec reserve/free 同样消失。

这证明删除了这一具体实例中的真实退休工作。它不证明没有 cache line 访问、没有写入、没有同步；control group 的 SIMD 扫描、期限读取、删除 bookkeeping 和锁仍存在。

## 3. 有析构需求时只保留 owner

| 类型 | resident Record 步幅 | F7 退休元素步幅 | Q8 退休元素步幅 | 真实 payload |
|---|---:|---:|---:|---|
| Boxed | 40 B | 40 B | 16 B | 单独拥有的 4KiB Box，仍须释放 |
| Owned | 56 B | 56 B | 32 B | 单独拥有的 64B Vec buffer，仍须释放 |

这些步幅来自实际寻址/Vec 扩容参数/Drop 递增指令；不是按 live 数量猜测 allocator/RSS。Scalar 和 Inline 的 resident 步幅分别为 40B、4,128B，而 Q8 对这两者没有实际退休元素数组。

Q8 Boxed 的 `0x1c542a lock xadd` 释放 shard；有等待者时 `0x1c5494` 先执行慢释放并返回正常后续路径。payload free 是 `0x1c5464`，按 16B owner 步幅前进，最后 `0x1c547c` 释放退休 Vec。

Q8 Owned 对应 `0x1c6ce4` 释放，`0x1c6d80` 为慢释放；payload free 是 `0x1c6d23`，按 32B owner 步幅前进，最后 `0x1c6d33` 释放退休 Vec。正常返回均在这些释放完成之后。

本 ELF 的 Key 是 u64，Key 无用户析构。任意有 Drop 的 Key 先于 Value 的语义由 tuple 字段顺序及 `storage_reclaim.rs` 的实际 native 测试保证，不能用这里的 u64 机器码替代 generic 正确性证明。原有异常清理边界没有扩大为“任何 panic 情况都锁外析构”。

**保留反向代码生成事实：Owned sweep 变大 379 bytes。** 新版本把 realloc 路径内联入该函数，状态/寄存器安排也变了。更小退休 stride 没有让所有实例的函数更小，更不能直接推导整个周期更快。

## 4. 普通 read/set 未增加新工作，但完整程序并非相同

严格比较只归一化函数内分支地址与 RIP 相对位移；保留寄存器、常量、字段 offset 和所有外部真实目标，不删除任何指令。结果如下：

| 类型 | read bytes / 指令数（两者相同） | read 差异 | set bytes / 指令数（两者相同） | set 差异 |
|---|---|---|---|---|
| Scalar | 471 / 133 | 1 个 panic 位置指针 | 1,771 / 435 | 5 个 panic 位置指针 |
| Inline | 494 / 140 | 1 个 panic 位置指针 | 2,059 / 485 | 5 个 panic 位置指针 |
| Boxed | 489 / 137 | 1 个 panic 位置指针 | 2,052 / 509 | 6 个 panic 位置指针 |
| Owned | 546 / 154 | 1 个 panic 位置指针 | 2,354 / 563 | 6 个 panic 位置指针 |

比较不是只看符号名或字节长度。全部差异地址都从 ELF PT_LOAD 和 R_X86_64_RELATIVE relocation 解出 Rust panic location：F7 文件为 `src/../../f7_store.rs`，Q8 为 `src/../../../../src/store.rs`；对应行列相同，分别为 `251:21`、`336:22`、`355:69`、`339:65`。实际业务指令结构相同，错误位置数据不同。

这些函数没有被折叠到同一地址，也不是 byte-identical。完整 harness、布局位置、分支历史、allocator/cache 状态仍可以不同；不能把这项静态结果当作吞吐相等或“普通路径不会发生任何测量回退”的保证。

## 5. 证据边界

本机 host 报告 64B cache line。记录/退休元素步幅变化能说明布局和逻辑传输改变，不能据此声称减少了多少物理 cache miss、RFO、内存带宽或一致性消息。没有采集 PMU，也没有运行性能矩阵。

这份审查确认单行候选确实删除了具体机器工作，同时保留 Owned 代码变大的反例。最终采用仍由完整生命周期计时、独立分配计数、普通路径回退观测和 native/durable 正确性共同决定。
