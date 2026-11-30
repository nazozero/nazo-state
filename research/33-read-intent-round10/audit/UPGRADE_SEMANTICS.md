# Upgradable 保留权与发布前升级：语义停止线

2026-11-30，P10 只读补查。未改生产源码、26 个冻结输入或 192 项面板，
未编译、测试或计时。这里给出两操作的顺序反例及固定依赖的源级条件，
不将推导称为已执行实验，也不把反例推广为所有 upgradable 方案的否决。

## 1. 历史检索发现什么

已用 `rg` 检索本地可见 nazo-state 研究工作区的 Markdown、Rust 源和 patch，以及本轮已获取的
#33 / #42 评论。这里只说明已取得材料的范围，不声称穷尽未获取的历史分支。

- P9 `4be945c` 的 `audit/COORDINATION_SOURCE_REVIEW.md`，小节
  “cold conversion to an upgradable prefix”，已审查：遇冲突后把写前缀降为 U，
  收齐 U，再**在 callback 前**逐把升为 W。它有明确的后续 reader-drain
  重建独占前缀反例，未进入测量。该拒绝不是发布前才升级方案的完整否决。
  [公开 P9 结论](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7265257980)。
- U8 的 upgradable checkpoint 已有实际 CPU / 写尾 / drain 反例，不默认采用；
  U9 / F9 保留该结论。它不是条件更新的先保留、callback 后升级实验。
  [公开 U8 结论](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7261189690)。
- 本地 F10 `42-core-architecture-round10/audit/COORDINATION_INDEPENDENT.md`
  已明确区分“准备期写者保留权”和“发布期读者排他权”，并指出 P9 旧候选
  不覆盖这个区别；没有完整路径采用证据。检索未找到已完成的通用 late-upgrade
  性能控制。因此机制并非全未被想到，但也不能说它已作为通用候选测过、拒绝过。

## 2. 被审核的精确变换

候选是：以既有同一把 parking_lot RwLock 的 upgradable guard 排除其他
writer；在 U 下观察 entries、取 TTL 时刻、运行任意 FnOnce callback，可能
继续编码 / sync；只有准备发布时才升为 W，并按现有方式发布和同步退休。
普通读在 U 保留期间继续按真实当前时间判断期限。

**FnOnce 本身不推出 callback 前必须排斥普通读。** 对不随时间自行改变的
状态，U 能保留 writer exclusion 和原生地址，允许读旧值；它是成熟的相位
拆分工具。但本项目还有精确 TTL 和条件更新合同，不能仅证明地址稳定就结束。

## 3. 单键 TTL 反例：两个合法操作，无其他 writer

现行[语义合同](../../../docs/semantics.md)规定：单键更新线性化且条件更新
不可分割；callback 看 immutable entry、运行一次；期限 D 为 exclusive，
在 D 及以后条目必须被普通读、更新和事务视为不存在。没有允许回滚 / 重跑
callback 或额外返回“重试冲突”的合同。

初态：A 保存 v1，有限期限为 D。更新 U 的固定 callback 规则为：观察 Some
就产生 `Put(v2, expires_at=None)` 并返回 `true`；观察 None 就 Keep 并返回
`false`。v2 不会过期。callback 只生成 staged 变更，不用 interior mutability。

| 顺序 | 真实允许的事件 |
| --- | --- |
| 1 | D 前调用 U，取得 A 的 upgradable guard；`Record::live` 判为存在，callback 的分支已决定为 Put(v2, 永久)、true；发布前暂停。 |
| 2 | D 后才调用普通读取 R。U 尚未升级，R 可取得 shared guard；`Record::live` 根据真实当前时间判 A 已过期，R 返回 None 并结束。 |
| 3 | U 继续，等待已有 reader 退出后升级成功，发布永久 v2，最终返回 true。 |

U 和 R 重叠，因此合法顺序只可能有两种：

| 假设的线性化顺序 | 与实际结果的矛盾 |
| --- | --- |
| U 在 R 前 | U 已把 A 换成永久 v2，R 必须返回 Some(v2)，不能返回 None。 |
| R 在 U 前 | R 的调用本身晚于 D，其线性化点必晚于 D；之后才线性化的 U 必须观察 None，按固定 callback 返回 false，不能返回 true。 |

两种顺序均不成立。反例无需跨 shard、其他 writer、可变 payload、锁公平假设
或时间采样误差。只要候选允许表中这个合法交错，单键线性化就已被破坏。
因此**按原样将观察 / 条件 callback 移到 U 下、发布前才升级，不是当前完整
合同的等价替换**。跨 shard 时，同一问题也能出现在读依赖到写目标之间。

现有 `Store::mutate` 先取得 W，再执行 `Record::live` 和 callback，直到发布
后才释放；因此步骤 2 的 R 必须等待并观察永久 v2，不能生成该反例。
`transact` 同样在完整 W 集之后取共同 `Instant`。相关源：
[`Record::live` / `Record::at` / `mutate` / `transact`](../../../src/store.rs)。

把共同 now 移到升级后不能自动修复：callback 已依据先前观察产生不可重放的
结果。允许 callback 重跑、静默丢弃结果或新增冲突失败会改变当前合同。

这个证明已穷尽两操作的两个顺序，足以拒绝**精确所述变换**；无需为它再写
可执行模型或 timing-sensitive 测试。本次没有写测试。

## 4. 锁顺序条件：一个排除的疑点，一个真实反例

固定 `parking_lot 0.13.0/src/raw_rwlock.rs` 的实际规则是：

- `lock_exclusive_slow` 在 `WRITER_BIT | UPGRADABLE_BIT` 任一存在时不取得
  WRITER_BIT，而是等待；普通 writer 不能在别人持 U 时提前封住新 readers。
- shared 快 / 慢路径以 WRITER_BIT 排除读者，不因 PARKED_BIT / UPGRADABLE_BIT
  本身排除读者。U 的所有者升级时才原子移除 U / 自身 reader 并置 WRITER_BIT。
- U 的获取本身排斥另一个 U 和 W；必须先按统一递增 shard 顺序收齐保留权。

因此“R 持低 shard shared 等高 shard；高 shard 普通 writer 先置 WRITER_BIT
等 U；事务升级低 shard 又等 R”这一疑似三方环，在**这份固定实现仍持高 U**
的条件下不能形成：中间那个普通 writer 不具备置位权限。不能将它作为已证
死锁或否决理由；也不能套用不同版本 / 不同锁的 writer-preference 描述。

但不能任意反转升级次序。P10 已有递增取 shared 的 `read_many`：T 持
U(A), U(B)，A < B；R 先持 shared(A)；T 若先升级 B，R 随后等待 shared(B)，
T 再升级 A 就等待 R，形成真实循环。**完整 U 集不自动赋予任意升级顺序安全性。**
候选至少需要统一递增 reserve / upgrade、与 read_many / checkpoint 的获取
次序一致、禁止 callback 重入；即便如此，后续 reader-drain 仍可让已升级的
前缀长时间挡读。没有由此获得无饥饿或已验证的实现结论。

## 5. 仍可讨论的范围及完整成本

没有有限期限的独立路径，或者在发现可能自然过期的读依赖后**先升级再取
共同 now / 执行 callback**的分支，理论上可避开上述交错。后者需要清楚的
条件、保守回退和新证据；不是现成的一行锁替换。本报告没有证明其通用收益，
也没有加入实现或面板。只读 all-Keep / read_many 不发布新状态，不受此条件
写反例直接否决；U8 checkpoint 的既有正确性证据也不因此作废。

原生寿命可以由 U 保持：排除表结构 writer，使借用与已保存桶位置稳定；发布
前成功升级排空旧借用，才允许移动 / 取走 non-Clone V。仍应在全部修改发布、
相关 guards 释放后同步 Drop 旧 owner，返回 owning remove 前交还唯一所有权。
失败出口须保持不发布、同步清理和 journal failed 的既有次序；成功 sync
到内存发布之间也必须持续保留 writer 排他，不能让同键写与 checkpoint 重排。
panic / 转换中间态的 RAII 和 Drop 顺序需要新实现自己的验证。

成熟 U 协议可以沿用当前 ordinary read 的代码，不必增加读者 registry、全局
epoch、引用计数或新一次必需原子操作。但它给修改路径增加 U→W 原子转换，
允许更多读者进入后还要排空；跨 shard 可能新增 guard 转换 / 容器成本，
all-Keep U 调用之间仍因每 shard 只有一个 U 而串行。源码上读路径不改，不等于
混合负载 CPU / writer tail 不变。U8 的完整反例继续提醒必须核对这些代价。

结论：**相位拆分是尚未通过完整验证的机制控制；其原样通用替换已遇到明确
TTL 语义停止线。** 保留有限条件路线为未验证讨论，不扩大当前冻结实验。

## 源身份

| 输入 | SHA-256 |
| --- | --- |
| P10 src/store.rs | `3694051041dfdd080f3b21e5f242191540d0c1e1a7824ae372073287f997320d` |
| P10 docs/semantics.md | `5cf45135d5b0414d9a9a6bcd1f78e70a6956f2169504d08222c3502e878d9bbb` |
| 固定 parking_lot 0.13.0 raw_rwlock.rs | `a4f071d3dd00512a07bc7301ea14b50aa28a2f12bfa04566b1d44f2d4d55e794` |

依赖源路径：`/workspace/scratch/f24e11454917/toolchain/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/parking_lot-0.13.0/src/raw_rwlock.rs`。
