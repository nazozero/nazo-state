# Lua R6：让 worker 状态留在原共享所有者内

这是两生产文件的待验证表示实验，基于已实际通过 R3 生命周期门禁的 R5 候选 `2293ae00d21419a96eda023257a7f0f38e964f8b`，其 sole parent 是当前生产基底 `c7218b734c300c207c6f69959338aad2eb4e9fb3`。R5 的 144 格普通 O3 结果仍为不采用；R6 没有编译、没有运行产品或取得性能结果，也未发布提交/ref。

## 机制与单独变量

R5 为尚未启动的网络 worker 增加了一个内联 `AtomicBool`，已测使 Executor 32→40 B、Waiters 1256→1264 B。有界正常 ELF 审计进一步观察到普通处理路径中的字段位移、调用边、参数提升和栈帧发生变化，但没有证明其中任何一项解释了约 10% 的单 TCP KV 吞吐损失。

R6 将该 network 原子放进原 busy Arc 已拥有的共享状态。`WorkerState` 只有两个独立的 AtomicBool，busy 保持第一个字段，并以 `repr(C)` 明确这一局部布局。Executor 仍只有原共享 Arc 和原 OnceLock sender；paused connection 保留同一 Arc 的克隆，不建立额外 Arc、锁、初始化器或注册表。

这个私有状态的 Deref 只返回 busy 原子，没有动态分发、分配或状态判断。现有 claim/release、暂停者的 Acquire 读取以及所有生命周期测试保持原表达式和顺序；network 仍按原 Acquire/Release 独立发布，未与 busy 合成位掩码或更换 CAS 协议。两个 cfg(lua) 的等待者类型随真实共享所有者改变，不进行 Arc 指针转换。

## 保留边界

Starter、reactor、Shutdown、亲和性捕获/恢复、首次启动握手、任务/permit 所有权、错误回收、Source 生命周期及持久化路径完全不改。`lib.rs` 与三个既有测试模块正文相对 R5 R3 逐字相同。测试专用 sender 安装只调整 network 的字段访问，不改变测试行为。

最初尝试显式将 Executor 字段改名为 state 的草稿保留在 `explicit-state-name-draft.patch`；该草稿未编译或执行，已放弃。当前版本用原 busy 句柄接口保留完整共同 oracle，实际生产 patch 仅修改 work.rs 与 client/pause.rs。

## 需要反证的代价

network 从内联对象搬到既有 Arc 内，使 configured() 的地址路径多经过一个指针。Lua 分流随后本来就使用同一个 busy owner，但源码不能证明编译器会复用该指针，也不能把初始化工作移出成本口径。完整普通 KV、EVAL、EVALSHA、FCALL、首次使用及累计 CPU/内存必须一起测量。Getter 使用原共享对象的事实不构成“零成本”结论。

预期 Executor 恢复 32 B、Waiters 恢复 1256 B、暂停等待者与 Runtime 不增长；都必须由真实构建验证。两个 bool 的结构体大小、Arc 句柄大小或布局推理不代替实际堆占用测量。即使尺寸恢复，也不保证 ThinLTO 将恢复原直接调用或消除吞吐回退。

后续先独立 peer review，再复用完整 R3 生命周期/未编译 Lua 门禁，随后正常全默认 O3 双臂实验。不会把 R5 的失败覆盖、对既有实验自动重试，或将这个 R6 叠入独立 Lua VM 阶段诊断。所有有效结果最终回到 PR #158，不开新 PR、不合并。
