# 纯内存配对回退：证据范围与采用限制

审查日期：2026-12-01。基线为 `af3f425c13d345e168eddb91dec60ee53baee237`，候选核心为 `925a0e7b12674ee8a19c16886a885c6c44a4b1a5`。本审查只读取冻结的 v4 二进制、现有收据与源码，未运行新的性能负载、未修改核心、未重新编译或选择更快的二进制布局。ELF 哈希、六组配对重算、符号定位和有限反汇编均在公共 `flock` 内完成。

**给 F 的结论：保留基线。本轮没有获得“纯内存端到端无回退”的采用结论。** 源码中没有给 `Store` 增加持久化字段或分支，可以排除某一类直接代码改动；它不能推翻实测配对中的吞吐下降与 CPU/op 上升。随机映射未固定、编译布局及轮次/运行顺序都尚未被因果隔离，不能把其中任意一个写成已经证明的回退原因。功能正确的独立 Async 原型与生产性能采用是不同的判断。[源码保留收据](validation/preservation.json)、[测量合同审计](MEASUREMENT_AUDIT.md)

## 1. 原始结果确实包含回退

重新读取 `results/screen-v4/cases/regression-r{1,2,3}-{write,mixed50}-t4-b64-memory-throughput-{baseline,candidate}` 的 `.stdout` 和 `.receipt.json`，逐个核实实际 ELF、成功退出、`ok`、零拒绝、操作计数、CPU 窗口资格以及配置。以下都是候选除以基线；吞吐大于 1 较好，CPU/op 小于 1 较好。这里的 `b64` 是 64 B 值，另有固定的 64 个键、256 个分片、4 个 caller、2 秒请求窗口。

| 工作负载 | 轮次 | 吞吐比 | CPU/op 比 | 执行顺序 |
| --- | ---: | ---: | ---: | --- |
| write | 1 | 0.894368 | 1.122284 | baseline → candidate |
| write | 2 | 1.386650 | 0.722848 | candidate → baseline |
| write | 3 | 0.699819 | 1.419127 | baseline → candidate |
| mixed50 | 1 | 0.937434 | 1.063847 | baseline → candidate |
| mixed50 | 2 | 1.130397 | 0.886593 | candidate → baseline |
| mixed50 | 3 | 0.856219 | 1.170329 | baseline → candidate |

这六个配对没有因 Async 拒绝率而改变分母：它们都是纯内存，拒绝数为零。12 个进程的 `request_cpu_ns / request_wall_seconds` 相当于约 3.939–3.975 个 CPU 核，均通过既定 CPU 窗口资格。这不足以将差异归因为 CPU 不饱和，也不排除自旋、缓存一致性、地址布局或外部调度影响。吞吐比与 CPU/op 比在 CPU 占用相近时接近互为倒数，是计量代数的一部分，不能当作两个独立的因果证据。

第二轮同时改变了前后顺序及轮次种子，且两个 cell 都在该轮候选较快；这只是未排除运行顺序/轮次影响的观察，并未证明“先运行就快”。三个轮次不能把顺序、随机映射、环境漂移和版本效果分离。本审查不删除坏样本，不以有利轮次替代配对结果，也不从这六个吞吐配对推导尾延迟通过。[独立重算与输入 SHA-256](validation/memory-regression-static/inventory.json)、[顺序生成器 `cases()`](run.py)

## 2. `--seed` 没有固定实际分片映射

源码链条是明确的：

1. `main_impl()` 的 `memory` 分支调用 `Store::with_shards(c.keys, c.shards)`。
2. `Store::with_shards()` 为该实例调用 `RandomState::new()`；它没有接受 benchmark 的 `c.seed`。
3. 读写路径用该实例的 `hash_builder.hash_one(key)`，再按 `((hash >> 32) as usize) & (shards.len() - 1)` 选分片。
4. caller `id` 的普通读写键为 `id + random_index * threads`。因此 4 个 caller 各自拥有不同的 16 个键，但没有各自拥有互不相交的分片。不同 caller 的键仍可能路由到同一把分片锁。

`c.seed` 固定的是操作选择 PRNG，键字节也固定；二者都没有固定 `RandomState`。每个独立进程重新构造 store，原始输出只记录 `default_hasher: true`，没有记录可重建的 hasher 状态、各键的实际分片或跨 caller 共享分片。不能从相同 `--seed` 推导相同锁争用拓扑。[Store 构造、路由与锁](../../src/store.rs)、[Memory worker](bench/engines.rs)、[工作线程与入口](bench/main.rs)、[配置和键生成](bench/config.rs)

这是一个具体的混杂机制：两个不同 caller 的热键若落到同一分片，它们的写入必须竞争同一写锁；若落到不同分片则可以并行。相同哈希还决定表内桶选择与标签匹配，因此只固定键和值的数量不能固定查找布局。该机制说明当前实验未控制一个可能影响成本的变量，**并不说明这次观测中的映射实际不同多少，更不证明它足以解释 30% 的某轮吞吐下降**。由于未保留映射，无法事后把每个结果按真实锁拓扑配对；重新生成新的 RandomState 也不能修复旧样本。

此结论不要求弱化默认哈希或给生产代码换用不抗碰撞的确定性 hasher。控制实验应保留默认哈希算法，并通过同一 `RandomState` 的克隆向两实现注入相同状态；生产默认行为不应为 benchmark 的方便而改变。

## 3. 一次有限的二进制比较

实际读取并校验的两个 v4 ELF：

| 版本 | SHA-256 | 文件字节数 |
| --- | --- | ---: |
| baseline | `0cbd9be6d47430f8f35620b6355bec20461f889575e9665bcf10f945c1b12dc3` | 14,899,240 |
| candidate | `a50cb2dde7386191c53811410565bddb0c5bcae87f7c4d04b77f702e0f9ce8d3` | 16,136,256 |

候选 harness 默认启用 `async-api`，基线 harness 通过 `--no-default-features` 排除这组 caller 分支。这里关闭的是 harness feature；两者的 Nazo 依赖都显式启用 `persistence`。两者使用 `lto = "thin"`、`codegen-units = 1` 和相同的 release profile。新增 Async 单态化代码可以改变编译单元和最终布局，但 Memory 使用泛型 `run<Memory>`，没有证据表明每次内存操作会经过一个 Async 模式分派分支。[构建命令](run.py)、[harness manifest](bench/Cargo.toml)、[入口的 cfg 分支](bench/main.rs)

一次 `nm -S --defined-only -C` 定位出了三个可唯一识别的内存函数。只对这些函数的既有地址范围执行 `objdump`；没有扫描或优化其他布局，没有递归重编译或测量。

| 已定位函数 | baseline / candidate 起址 | 两者长度 | 两者静态反汇编指令数 | 保留目标身份后的残留差异 |
| --- | --- | ---: | ---: | ---: |
| `MemoryWorker::read` | `0x18bfc0` / `0x1b45a0` | 502 B | 151 | 1 处 |
| 原生 `Store::mutate` 的 `insert` 实例 | `0x168170` / `0x183e00` | 1,542 B | 395 | 7 处 |
| `run<Memory>` 的工作线程函数 | `0x170440` / `0x1934c0` | 7,947 B | 1,616 | 37 处 |

归一化保留函数内指令偏移、寄存器、普通立即数、分支的函数内目标、间接调用寄存器与外部目标名称，只将指令地址和 PC 相对位移去除。进一步只看“指令形状”时，三组都相同：没有观察到这些函数本体新增的指令或分支结构。**这一级比较故意不验证外部目标、GOT 槽与常量数据的语义，不能称为完整热路径机器码等价。** 保留外部身份的保守输出并不完全相同，差异包括匿名常量/位置元数据以及 `RawTable::reserve_rehash` 在两 ELF 中不同的合并符号名称；本轮没有递归核实这些目标。静态指令数也不是运行中 retired instructions/op。[比较方法与逐函数结果](validation/memory-regression-static/comparison.json)、[精确反汇编命令与范围](validation/memory-regression-static/disassembly.json)

这个结果可以支持“在这三个函数本体未见直接新增指令形状”，不能支持以下跨越：

- 不能把匿名数据或 `_DYNAMIC` 槽的符号显示相同当作其内容已经核验。
- 不能由函数本体形状相同推导所有被调用代码、代码地址/对齐、缓存行为和运行时分支频率相同。
- 不能由函数长度相同推导整体 ELF 布局相同；地址和文件大小已经不同。文件大小包含调试信息等内容，也不能直接换算成热指令缓存占用。
- 不能由机器码部分相同推导随机分片布局、allocator 状态、调度或端到端吞吐相同。

因此，完整内存热路径的机器码语义等价及本次回退原因仍为**不可判定**，而不是“比较已证明零开销”。保守归一化结果与差异文件完整保留在 `validation/memory-regression-static/`，便于 F 复核。

## 4. 最小的后续因果控制，不在本轮执行

如果 F 需要区分实现变化与随机映射，可预登记一个小规模成对实验，只复现当前有问题的两个纯内存 cell。使用同一专用 caller 同时引用两个固定 revision，通过现有 `with_hasher_and_shards` 给两个 store 注入**同一份默认 `RandomState` 的克隆**，在计时外保留各键哈希/分片、分片占用和跨 caller 共享关系，并验证两边相等。采用同一操作序列与同一预填充状态，整个配对块持公共锁，用预登记的 ABBA/反向顺序及同实现 A/A 判断该环境的可重复性。该实验不需要改变生产核心或哈希安全属性。

单一 caller 的双 revision 构建本身也是新的实验条件，所得结果只能解释这个受控条件；它不能追溯修改 v4 的历史测量，也不能单独替代最终用户 caller 的无回退门。如果同映射、A/A 与顺序控制后仍有差异，再由证据决定是否需要定位布局或 runtime 成本。不得先不断换种子、换键、换编译参数，直到出现有利结果。

## 5. F 当前可以采用什么结论

可以采用：候选保留原 `Store` 源字节；默认实例仍具有独立的随机哈希状态；现有 v4 配对未控制这个状态；所检查的三个函数本体未见新增指令形状；实测中存在方向翻转和明显不利配对。这些结论同时成立。

不应采用：纯内存零回退、强路径性能目标已经通过、回退已经由 RandomState 或 ELF 布局解释完毕、因此可以删除坏配对，或以弱化持久化确认来抵销其他语义路径的回退。也不应从两个 2 秒内存 cell 推导长期稳定吞吐。保留基线和全部原始记录；Async 实现可作为独立、显式语义的研究交付供审查，性能采用条件仍未满足。[第一性原则与采用门](FIRST_PRINCIPLES.zh_CN.md)
