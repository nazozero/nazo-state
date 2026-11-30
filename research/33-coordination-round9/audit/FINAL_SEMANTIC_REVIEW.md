# P9 最终报告与 F 交接的独立语义审查

## 审查结论与固定文档

**以下固定版本在研究结论、采用边界和证据适用范围上通过审查。没有剩余的语义阻断项；该结论支持发布研究结果，不支持默认采用候选。** 报告和交接明确保留普通 mixed50、全分片 CPU/写 P99、既有逆序控制及 durable 极端尾部的反证，没有以热点优势宣布整体问题已解决。

| 文档 | SHA-256 |
|---|---|
| `REPORT.zh_CN.md` | `3d90d0ae081405f28dec1d938d452bef3c0529ab59de79c68b793aaed44afa9e` |
| `F_HANDOFF.md` | `f82d4afaa197c783fed6956eca93d237974e35c6fd7cf266fbcc40fb53d69227` |
| `audit/FORMAL_ELF_REVIEW.md` | `f40ad3e0bfb020463e4228e6962f7c10ebe7abd76a7eb1a62cc8a4a43fe7556b` |

本次交叉阅读了实际 `src/store.rs`、`tests/coordination_round9.rs`、最终 durable harness、测量计划、接收绑定、正常/持久化汇总及独立数值审查、分段诊断、无样本 profile 记录和最新 F/U/S 刷新。此前本审查者还独立读过 F8 和所用 parking_lot/lock_api 源码，并完成冻结 ELF 的局部反汇编和数据目标核对。

这里没有重新运行测试、编译或 benchmark，没有修改冻结生产源、测量计划、回执或 ELF。完整原始数字重算由 [FINAL_NUMERIC_REVIEW.md](FINAL_NUMERIC_REVIEW.md) 及其独立脚本负责；本记录检查文字所声称的含义是否超出源码、测试与测量合同。

## 1. 作用范围和进展性质

报告正确区分了三种关系：当前表表示下同 shard 的结构/借用保护，取得完整锁集前的前缀持有，以及 callback 到发布期间所有声明键之间的依赖。普通两键事务只锁涉及的不同 shard；`all256-point` 是主动声明覆盖全部 256 个 shard 的宽事务。Keep 事务的读角色与普通 `Store::read` 没有混同。

被测候选的第一次失败发生在任何 entry 观察、TTL 统一取时、callback、staged 修改及 WAL 提交之前。清空已有 guard 不会使已暴露的 entry 引用失效，也不需要 callback 重放。单独等待失败 shard 时不持其他 shard；接着使用原全局递增阻塞获取。因此没有旋转 pivot 所引入的无界重试交换活锁，且不引入相反的阻塞锁序。报告同时保留了必要限制：fallback 仍可能再次持前缀等待，底层不公平锁也没有无饥饿保证；它不是普遍非阻塞的事务算法。

旋转 pivot 的拒绝依据是公平调度下仍可无限交换两个部分锁集的算法反例，未被描述成硬件实测。upgradable 方案的拒绝也准确：低 shard 先升写、高 shard 再等待读者时，普通读排除会重新出现。它们没有进入正式面板，不享有测量资格。

## 2. parking_lot 锁交接的具体版本

报告使用的 0.13.0 行为与实际依赖相符：普通解锁释放后唤醒，正常唤醒的等待者重新竞争；自动 eventual fairness 已移除，不能继承 0.12 的周期公平解释。`try_write` 的零状态 CAS 可因 PARKED-only 失败，失败次数不等于活动 callback 冲突次数。

分段结果只直接计数 voluntary context switches。最终文字已改为「记录到更少的 switches，与源码所示的前缀等待缩短相容」，没有将一次切换等同一次锁所有权交接、futex 系统调用或 cache-coherence 事件。未取得任何栈样本的四次 profile 也没有被转化为函数占比或 CPU 原因分析。

## 3. 原生生命周期与受控等待见证

native 测试的实际操作是每次 `transaction` 返回后立即读取旧 owner 的析构计数。报告和交接已准确表述这一时序；返回前同步退休的结论由生产源码先释放 guards、再同步销毁 owning 旧值、最后返回的顺序与测试断言共同支持。单独一个返回后断言不能排除非常快的异步实现，这一限制现已明确。

最终 owning remove 保留 Box payload 地址、所有 owner 恰好析构一次、部分重叠 writer 及全状态 Keep 观察者，分别检验了实际所有权、退休和原子状态合同。成功路径的同步旧值析构包含在完整 public call 中，完整 Store Drop 的测量另报；没有用异步回收或字节序列化替换 native 路径。

Linux 见证观察的是 before-callback 阶段线程 `State=S` 和包含 futex 的 `wchan`。最终报告说明未解析 futex 用户地址或调用栈。受控高 shard 读者、先看到睡眠再启动低 shard 读者，以及 F8/reverse 的预期阴性结果共同支持该特定准入等待下的进展观察；没有声称这是每条尾部的锁地址追踪或一般等待时长上界。

## 4. 正常性能与普通负载反证

正式 294 个 normal 进程与 36 个 durable 进程是不同面板，合计 330 个进程及 183,900,000 次 public call。热点、一对共享 shard、disjoint、部分重叠、全 256 shard 和普通 bytes 角色都按实际调用类型命名。一次两键或 256 键事务仍只计一次公共调用，没有把键修改数冒充吞吐。

吞吐/CPU 与逐次延迟采用不同 pass；比值先按相同重复直接相除，再计算中位数和范围。报告未乘中位数生成 candidate/reverse 比值，也未用条件间不同操作合同混合排名。角色不足 100,000 个样本时不提供合格 P99.9。

ordinary mixed50 单线程读/写 P99.9 的三次不利方向、全 256 CPU/op 与写 P99 的三次不利方向，以及存在明显波动的 ordinary mixed20/read 控制，都进入了不采用决定。既有逆序释放在同一 F8 接收端、同一 ELF 中比新候选更强，但其自身普通与 disjoint 反证也没有被豁免。热点正向数字和普通反例同时保留。

普通 bytes 的路径不包含事务或 checkpoint；它是回归控制，不是 U 的固定到达实验重现。报告没有把新算法对普通静态同形路径的运行差异直接认定为算法因果，也没有用「代码没变」或「噪声」删除不利观察。

## 5. 持久化范围和极端尾部

durable 完整路径保留原 WAL/Committer、同步确认、callback 内 Vec64 构造和调用内旧值退休；每个批次完成后验证活跃状态，再 Drop、clean reopen、核对最终状态、Drop。最终文字已明确：reopen 校验的是按确认写次数推导的终态版本与 payload，不是每次 ACK 后都重新打开，也不是逐个重放并核对所有历史版本。

1-worker 只有 5,000 个写延迟样本，P99.9 保持不可用。8-worker mixed50 的极端读/写 P99.9 比值以同一个重复的两条观察呈现，列出绝对值并说明不是三重复稳定倍率。三重复中的反向项没有被中位数掩盖。

逻辑 worker pair 分离不等于 RandomState 物理 shard 碰撞相同；因此该面板是实际完整路径负控与终态恢复检查，不是锁准入成本的隔离实验。ext4、真实 sync 调用、clean reopen 及继承的进程终止测试都没有被提升为物理介质掉电认证。

## 6. ELF 证据的适用边界

报告的 ELF 数值与实际保存证据一致：all256 的 F8/candidate 局部帧均 31,000 B，各有 12 个静态 memcpy 调用点且均有 2 KiB 的排序数组到 IntoIter 复制；NativeVec pair 为 504→536 B；三个 bytes worker 各为 5,100 B / 964 条指令。

all256 的帧值是调用者的局部帧，不包括寄存器压栈、返回地址或冷 helper 自身帧，不等于整个调用链最大栈用量相同。12 是静态调用点数，不是动态流量。pair 的栈物化证明冷接口需求可能改变普通路径代码生成，但没有量化其对具体吞吐或尾部的贡献。

bytes worker 先按自身代码偏移和引擎别名归一化；实际 RIP 数据/GOT 对象地址没有被笼统抹去。perform/put 剩余差异只有在实际解码等价跳表和 panic 位置后才做第二层特定归一化。静态同形不保证代码地址、对齐、运行时对象布局、调度或物理资源相同，报告保留了这一限制。

## 7. CPU、诊断和外部继承

process CPU 的探针在 throughput wall 两侧，worker CPU 探针被各自 wall 包围；前者不是严格同窗测量，外侧差值未单独测量。最终报告已去掉暗示差值必然很小的用语。预声明 sanity gate 通过只验证列出的数值约束，不证明物理独占、稳态或精确 blocked 时间。schedstat、context switches、采样 pre/post 与普通延迟也没有通过相减强行拼接。

阶段诊断的最慢联合样本份额是条件子集的结果，不是总体 P99.9。pre 包括 hash、准入、lookup 与探针；voluntary 减少不推出 CPU 必然减少，全 256 与 overlap 的反例被保留。共享 flock 是协作约束，guest 结果没有被称为宿主机独占测量。

U9 checkpoint 在拥有独立 snapshot bytes 和 journal 所有权后释放 shard；P9 在事务形成完整锁集前一次释放前缀，二者阶段不同。最新公开 U 状态与源码兼容性推论没有被替代成 P9+U9 的构建、生命周期、故障恢复或性能资格。普通 U mixed20 没有事务或 checkpoint，本轮没有宣称修复其历史尾部。F 接收端变化后需要重新核对合同和新的 source/ELF，旧资格不自动传递。

## 本次审查后的决定

已落实的文字修正为：返回后析构断言与源码证明分开、受控 futex 见证不冒充地址追踪、voluntary 计数不冒充锁交接数、批后 reopen 限定为终态恢复、process CPU 外侧窗口不假定大小，以及 ELF 三项结论的枚举修正。

这些修正没有改变任何测量、补丁或采用决定。**最小候选继续作为完整路径验证过的研究结果交给 F；生产默认保持现状。** 文档今后若修改，应按新的字节重新绑定审查身份，尤其不得删去普通回退、durable 极端尾部或全分片尚未解决的限制。
