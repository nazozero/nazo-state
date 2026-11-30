# 冻结 ELF 独立审查：数组迭代、热路径与普通 bytes 对照

## 结论

冻结的正式 ELF **不支持「candidate 的 N=256 因再次借用 `order`，比 F8 多复制一次 2 KiB 数组或增加栈帧」这一解释**。两者相应的 `NativeScalar::all256` 都有相同数量的 `memcpy` 调用点，局部栈帧均为 31,000 字节。数组地址和存活区间发生变化，但不能从源码中的数组 `Copy` 推断额外运行成本。

**N=2 的 `NativeVec::pair` 确实发生热路径代码生成变化**：candidate 的局部栈帧多 32 字节；F8 用寄存器和条件移动整理两个分区 ID，candidate 将供冷 helper 使用的连续 `order` 数组物化到栈上，并使用条件分支交换。冷 helper 不执行时，这些变化仍存在。它们是否以及贡献多少实测回退，本审查没有因果测量。

**完整普通 bytes worker 在 F8、candidate、reverse 三者中，经过严格的自身代码地址和引擎别名归一化后同形**，不是只核对了源码。其 `perform`、`put` 及独立 `NativeVec::point` 对照所余差异，已逐项解码为等价跳表或 panic 源位置元数据。这个事实排除了「普通 bytes worker 实际执行了新增事务 helper」的解释；不能据此删掉普通负控中的实测回退，也不能证明回退都来自环境噪声。

## 固定输入和范围

- ELF：`/workspace/scratch/8fc155a8ccb5/artifacts/bin/bench-coordination`
- SHA-256：`dd6584fc801e25758501fe09fc68af32aeab5a24343fb7f0acc94755e3fa0df0`
- 工具链：Rust 1.100.0，x86-64 Linux。
- F8 对照：`cb6b816923bd6f074599e7eda7afed3dea2df7d5`。
- 本次只读源码和已有 ELF；没有编译、运行 benchmark、替换依赖或修改正式 source / FROZEN / ELF。
- `nm`、`objdump`、ELF 数据解码均持有 `/tmp/nazo-state-round5-timing.lock`，并固定 CPU 0。具体采集时间、符号完整名称、地址与长度见 [disassembly-manifest.json](elf/disassembly-manifest.json)、[bytes-disassembly-manifest.json](elf/bytes-disassembly-manifest.json) 和 [selected-symbols.json](elf/selected-symbols.json)。

这里只保存选定函数的局部反汇编，不导出整个 ELF。函数地址均指 ELF 虚拟地址，不是进程加载后的 ASLR 地址。

## N=256：没有额外的数组复制调用点或栈帧

审查的是 `Store<u64, NativeScalar, BuildHasherDefault<DefaultHasher>>` 实现的 `Native<NativeScalar>::all256`。事务被内联在这个完整调用中。

| 引擎 | 函数地址 | 代码长度 | 局部栈帧 |
|---|---:|---:|---:|
| F8 | `0x201080` | 5,071 B | `0x7918` = 31,000 B |
| candidate | `0x214b30` | 5,267 B | `0x7918` = 31,000 B |
| reverse | `0x20abe0` | 5,339 B | 作为释放顺序对照保存；本结论比较 F8 与 candidate |

F8 和 candidate 均先压入相同六个寄存器，然后七次 `sub rsp,0x1000` 并逐页触碰，最后 `sub rsp,0x918`。上表未把六个寄存器共 48 字节和返回地址计入局部帧。

两者各有 **12 个 `memcpy` 调用点**：10 个直接经 GOT 调用，另 2 个经此前由 `memcpy` GOT 加载的 `r12` 调用。该数量是静态调用点数量，不是动态执行次数或总内存流量。

| 动作 | F8 | candidate |
|---|---|---|
| 复制分区 ID 到 `order` | `0x2013ed`，目标 `[rsp+0x7118]` | `0x214e9d`，目标 `[rsp+0x6118]` |
| 排序调用 | `0x2013f3` | `0x214ea3` |
| 将已排序数组复制给数组 IntoIter | `0x20143e`，源 `[rsp+0x7118]` | `0x214ef0`，源 `[rsp+0x6118]` |
| 上述 IntoIter 的目标和长度 | `[rsp+0x120]`，`edx=0x800` | `[rsp+0x120]`，`edx=0x800` |
| 冷 helper 调用 | 无 | `0x215051` → `0x1f9e60` |

candidate 为后续冷路径保留可借用的 `order`，F8 不需要再次借用；但在这个实际编译产物里，优化器安排了不同栈位置而没有增加上述帧大小或复制调用点。没有建立逐分支动态内存访问计数，也没有声称两个 `all256` 函数整体相同。

## N=2：冷路径需求影响了热路径

审查的是 `Store<u64, NativeVec, BuildHasherDefault<DefaultHasher>>` 实现的 `Native<NativeVec>::pair`。

| 引擎 | 函数地址 | 代码长度 | 局部栈帧 |
|---|---:|---:|---:|
| F8 | `0x202c90` | 4,958 B | `0x1f8` = 504 B |
| candidate | `0x216810` | 5,415 B | `0x218` = 536 B |
| reverse | `0x20c900` | 5,337 B | 另存反汇编，避免混同获得锁与释放锁的影响 |

两者仍有相同六次寄存器压栈，因而 **32 B 差异**来自局部帧。

F8 在 `0x202d25` 比较两个 ID，在 `0x202d2b` 和 `0x202d3a` 用 `cmova` / `cmovb` 选择顺序，后续保存在寄存器。candidate 在 `0x2168a2` / `0x2168aa` 保存分区 ID，并在 `0x2168b2`–`0x2168ca` 复制成连续的 `[rsp+0x140]` / `[rsp+0x148]` 数组；`0x2168d2` / `0x2168da` 重载后比较，`0x2168ed` 条件跳转，必要时 `0x2168ef` / `0x2168f7` 交换数组元素。这些指令都位于首次获取锁前。

candidate 的失败分支在 `0x217a3a` 调用同一个 `0x1f9e60` helper。helper 长 553 B，局部帧 24 B，先清空并释放前缀，再独占获取和立即释放失败分区，然后按完整 `order` 阻塞获取且去重。helper 的符号显示 `NativeInline`，但 `NativeScalar` 与 `NativeVec` 调用均直接指向它：这里是等价的锁管理代码被编译器合并，不能据符号拼写误判实际数据类型或调用路径。

这一结果说明 `#[cold]` 只影响布局与优化偏好，不保证调用者的普通路径没有新增物化成本。未加入任何针对这 32 B 的事后源码优化，也没有据此把所有 pair 回退归因于它。

## 普通 bytes：完整 worker 和被调函数

worker 实际符号是 `std::sys::backtrace::__rust_begin_short_backtrace::<bench_coordination::execute<ByteCase<Store<[u8; 16], Vec<u8>, BuildHasherDefault<DefaultHasher>>>, 0>::...>`，包含完整 worker 循环。名称中的 `0` 是对应实例的 const 参数，不是只截取了某一条 point 操作。

| 路径 | F8 地址 | candidate 地址 | reverse 地址 | 三者每个函数长度 / 指令数 |
|---|---:|---:|---:|---:|
| bytes worker | `0x1c8e60` | `0x1c7a70` | `0x1c6680` | 5,100 B / 964 |
| bytes `perform::<0>` | `0x1de6f0` | `0x1de1d0` | `0x1ddcb0` | 1,297 B / 318 |
| bytes `put` | `0x219ee0` | `0x21ac50` | `0x21a390` | 1,189 B / 314 |
| NativeVec `point` | `0x203ff0` | `0x217d40` | `0x20dde0` | 533 B / 151 |

### 归一化规则

[compare_normalized.py](elf/compare_normalized.py) 仅消费保存的反汇编，不执行 ELF。第一层规则：

1. 函数内部控制流目的地址变为相对于函数入口的偏移。
2. 外部直接 call / jump 保留完整目标符号，只统一三份 crate 的名称。
3. RIP 相对地址保留解析后的实际 GOT / 数据对象地址；没有将所有地址一概删除。
4. 指令顺序、偏移、寄存器、常数、栈偏移均保留。

bytes worker 第一层即全同，三者规范化 SHA-256 均为：

`de0c82b5bc041ae17b618985b12834b34704e1fe7b6e4244d82db035ea352d20`

其余函数第一层仍有差异；原始 diff 文件保留了它们。只有实际读取 ELF 数据、核对语义后，才做第二层特定数据目标归一化。第二层全部相同；结果在 [NORMALIZED_COMPARISON.json](elf/NORMALIZED_COMPARISON.json)，解码数据在 [DATA_TARGET_REVIEW.json](elf/DATA_TARGET_REVIEW.json)。

### 实际读取的跳表和 panic 元数据

bytes `perform` 的五项跳表分别位于 F8 `0x15b44`、candidate `0x15b30`、reverse `0x15b1c`。读取五个 little-endian 有符号 32 位偏移，并以各自表地址为基址解码后，目的地址相对于各 `perform` 入口均为：

`[190, 238, 222, 376, 1088]`

这与相同五个 `Pattern` 分支对应。保留实际字节与绝对目的地址，未仅凭表长度认定相等。

剩余差异是 24 B 的 Rust panic `Location` 对象：store.rs 的 `251:21`、`336:22`、`355:69`、`339:65`，及 bench `src/main.rs` 三个引擎宏展开分别在 `279:1`、`280:1`、`281:1`。前四类除 crate 所在绝对目录不同外行列相同；后一类是不同宏调用位置。文件字符串指针使用 ELF 重定位解码。另核实 GOT `0x34c468` 指向 `core::panicking::panic_bounds_check`（`0x21f02f`），GOT `0x34c638` 指向 `core::option::unwrap_failed`（`0x21ef80`），没有抹去成功路径数据值差异。

### 可以与不可以推论的事

这些普通 point 路径没有新增事务 helper 的指令执行。普通回退不能仅用「事务锁算法多做了释放和获取」解释，更不能以源码没变代替对照。

代码地址仍然不同。例如 bytes worker 入口相对 64 B 边界的偏移为 F8 32、candidate 48、reverse 0。代码布局可能影响缓存与分支行为，但本次没有硬件事件、同地址重新链接对照或每次 tail 的调度追踪，不能认定任何一种原因。运行时哈希表布局、工作集、系统调度与噪声也不因静态同形而被消除。正式面板的负控结果必须原样进入采用决定；静态同形既不撤销实测回退，也不把它自动升级成算法因果结论。

## 后续仅可作为独立实验的改动

`for &id in &order` 可以作为将来减少数组 IntoIter 复制的源码实验，但当前 F8 和 candidate 都已有对应复制；本次不能声称它是 candidate 独有回退的修复。N=2 的地址物化是否能通过更小的 helper 接口避免，也必须由新的固定源码、ELF、普通负控和完整路径数据证明。当前冻结面板不应混入此类调整。

复核本审查的归一化输出可运行：

```sh
taskset -c 0 python3 research/33-coordination-round9/audit/elf/compare_normalized.py
```

读取正式 ELF 重新反汇编时，仍须持有公共 timing lock；可以使用 manifests 中每个 `[address, address + size)` 区间，并以 `objdump -d -C -M intel` 仅导出该函数。
