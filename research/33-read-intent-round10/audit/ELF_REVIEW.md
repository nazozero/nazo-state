# P10 实际 ELF：readonly 策略没有复制整个 worker 循环

## 结论

**正式 normal ELF 中，stable 和 RandomState 各有一个 `worker_phase`，策略判别仍位于 `read_pair` 角色分支内。没有发现按 `baseline_keep` / `candidate_shared` 模式拆出的完整 worker loops。无需给 benchmark adapter 添加 `#[inline(never)]`，更不需要改核心 `transact` 的编译边界。**

这项结论来自实际 ELF 的符号、指令、分支目标和 jump table，超出了“源码使用同一个泛型类型”的假定。它只说明同一个 hasher/同一 pass 下，零 readonly 请求不执行 mode 判别，也不会因 mode 选择另一份 ordinary worker 循环；它不声称两个运行的时间、动态等待或物理 cache 行为相同。

## 1. 身份与审查操作

| 项目 | 内容 |
| --- | --- |
| 原始编译目标 | `/workspace/scratch/b33a0b663bb4/build-bench/release/nazo-read-intent-bench` |
| 正式 normal 副本 | `/workspace/scratch/b33a0b663bb4/executables/p10-normal` |
| 两者已核对的 normal SHA-256 | `e0d9aa15e540a948b51a6e729e7560bcb5cf3aa36db3f10436461eeb2d1ccacc` |
| ELF 文件大小 | 4,139,256 bytes |
| 实际操作 | `nm -SnC`、`objdump -d/-l/-S`、读取 ELF64 `.rodata` jump table、SHA-256 |
| 此审查是否执行目标 | 否 |

原始 build 路径之后将用于 census 编译，可能被覆盖；不能再把该路径当前内容自动视为上述 normal 身份。正式性能使用已复制、校验的 `p10-normal`。后续若 normal SHA 改变，本结论必须重新核对，不能只因文件名一致而继承。

最小持久证据为 [ELF_CONTROL_PATHS.json](ELF_CONTROL_PATHS.json) 与 [ELF_CONTROL_PATHS.txt](ELF_CONTROL_PATHS.txt)。前者保存已解析的函数和分支地址、原 ELF SHA；后者保留入口至 role dispatch/局部 mode 判别的实际指令 bytes。完整函数已经只读检查；这些最小摘录并非整个 ELF 的替代品，完整字节身份仍由上述 SHA 绑定。

## 2. 实际 worker 和统一循环

| 项目 | stable `DefaultHasher` | `RandomState` |
| --- | ---: | ---: |
| 唯一 `worker_phase` 入口 | `0x295a0` | `0x2c6c0` |
| 符号正文 bytes | 12,565 | 10,125 |
| 函数内 `sub rsp` 静态保留 | `0x318` = 792B | `0x318` = 792B |
| 单一 trace 循环入口 | `0x29772` | `0x2c892` |
| 下一 trace element 的公共回边 | `0x29750` | `0x2c870` |
| role 间接跳转 | `0x297f0` | `0x2c91a` |
| `.rodata` 的四项 role jump table | `0xa47c` | `0xa48c` |

这里的 792B 只是该函数显式栈空间保留，不包括保存寄存器、返回地址、被调用函数或整个线程峰值，不能将它当作完整调用栈占用。

ELF 中没有额外按 readonly mode 命名或复制的 `worker_phase`。入口至 trace 循环、每次 latency 开关和 role jump 只执行一套控制流；mode 的内存读取/比较不在循环外。warmup 和正式 phase 使用这个相同 worker 方法，但它们的计时/输入和是否记录延迟仍按正常参数区分。

从 ELF64 `.rodata` 的四个 signed relative offsets 实际解码得到：

| Role | stable 目标 | RandomState 目标 |
| --- | ---: | ---: |
| ordinary read | `0x297f2` | `0x2c91c` |
| independent write | `0x29fc0` | `0x2cc00` |
| readonly pair | `0x29840` | `0x2c990` |
| writable pair | `0x29c10` | `0x2cab0` |

这对应 `Role` 的顺序 `[Read, Write, ReadPair, WritePair]`，没有将 all-Keep 事务的 readonly role 误标成 ordinary read。

## 3. mode 判别的位置

stable 版本先在 `0x297f0` 根据 role 跳转。只有 readonly pair 入口 `0x29840` 随后抵达：

```text
0x2985c  cmpb $0x1,0x30(%rax)   # engine.mode
0x2986f  jne  0x2a25b           # baseline Keep transaction
0x29875  ...                    # candidate read_many
```

RandomState 版本同样先在 `0x2c91a` 做 role dispatch。readonly pair 从 `0x2c990` 进入，随后：

```text
0x2c9a8  movzbl 0x40(%r15),%eax # engine.mode
0x2c9ad  mov %al,0x50(%rsp)
...                            # 两条路径共有的键 hash/路由工作
0x2ca0c  cmpb $0x1,0x50(%rsp)
0x2ca11  jne  0x2cd56           # baseline Keep transaction
0x2ca17  ...                    # candidate read_many
```

因此 LLVM 确实有局部工作共享与布局决定，但没有把 mode 判别上提为两套完整 trace 循环。ordinary read、independent write、writable pair 不通过这个 mode 判别。它们仍可能在执行中因为 readonly 操作的不同锁占用和调度而得到不同延迟；这是本实验要观察的实际相互影响，并非代码路径不一致。

readonly 路径并非没有 allocation：例如 RandomState candidate 分支在 `0x2ca17` 设置 `malloc` 请求大小 `0x20`，随后调用分配器保存二键 guard vector。新 API 删除的是独占权限和不需要的写事务框架工作，不是凭本审查宣称消除了所有 guard 分配。

## 4. 可以和不可以得出的结论

可以说：两 mode 在同一个正式 ELF 内；每个 hasher 有同一个 worker；role dispatch 后只有 readonly pair 检查策略；没有为本轮添加 adapter/core outline。这减少了 P9/F9 先前跨源码/完整 worker 布局差异中的一个具体混杂。

仍不能说：

- 零 readonly 控制必须获得相同 wall/CPU/尾部；ASLR、分配地址、调度、频率、runqueue、共享宿主和 cache 状态仍可不同。
- RandomState 两个进程的 shard 路由相同；它们仍使用新的随机 hasher 状态。
- readonly API 的全部收益来自 shared lock 模式；旧/新 API 同时还有键所有权、重复键检测、staging 和各自局部代码生成差异。
- stable 与 RandomState 的 worker 机器码相同；上表本身已经显示其不同正文大小和布局。
- 源码不改 ordinary 方法就足以解释每个动态性能结果。本审查只绑定这个具体 normal ELF，不能外推到另一个构建或调用上下文。

因此正式报告仍需完整保留零 readonly 控制的全部正反结果、逐角色尾部、CPU 资格和 RandomState fresh-routing 边界。没有必要为追求更漂亮的 ordinary 控制数据再改变编译策略或重建候选。
