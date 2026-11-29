# 事务释放顺序：已知假设、当前机器码与定向控制

## 状态与结论

**存在具体、可检验的额外协调窗口；尚未证明它解释正式测量的慢路径或改变释放顺序有净收益。**
当前 normal ELF 确实按低 shard → 高 shard 释放。低 shard 的普通解锁可能先唤醒或允许
另一事务进入，然后才继续释放高 shard。同一对 shard 的后继事务因此可能在一次操作中
经历两次锁竞争。第二次可能只自旋，也可能排队；静态代码不能证明实际发生了第二次
futex sleep/wake。

按父任务的新授权，已在独立 [unlock-order](../unlock-order/README.md) 目录准备完整
Store 控制及三版本 harness。**未编译、未运行测试、未运行负载；正式 src 与正式 harness
完全未改。** 控制仅改变 all-Keep 正常返回与成功发布后的释放顺序。错误及 panic 仍用
原有 RAII 行为。它是第七轮已经提出的释放顺序假设，不是新算法或已通过的生产改进。

## 1. 第七轮已有明确先例，但没有找到 reverse-only 测量

P 固定提交 `8250e7456092ccb880f4ef38478255d44b47d9f5` 的
[PRIOR_ART.md 第 146–170 行][prior] 已明确提出 “Release transaction shards in reverse
acquisition order”，预测同 shard 集合事务可减少先进入首锁、再等后继锁的窗口，并保留：

- 其他事务或点操作可以直接竞争稍后 shard；反向释放不保证后继事务完全无阻塞。
- 总排序的拿锁规则承担死锁避免，释放方向不替代它。
- 若要覆盖 Keep、callback panic、commit Err，需要统一覆盖这些出口。

该文第 122 行将这些项标为假设。第七轮正式
[REPORT.zh_CN.md 第 23–34 行][round7] 列出的控制是 Baseline、Stack、Fair、Mutex、Inline、
Parked；其中 Fair 改的是显式公平移交，Stack 改的是 guard 容器。它们的实际不利结果应
保留，但无法作为仅改变普通解锁顺序的实验结果。`controls/tests/contracts.rs` 中
“reversed” 是调用者传入 key 顺序的测试，也不能充当反向解锁证据。

本次只读搜索覆盖当前仓库、旧 P/F 工作树及可用 scratch 研究文档/源码，未找到独立的
reverse-only 控制、测量配置或结果。唯一专门讨论此假设的命中是上述 P 第七轮文档。
结论限定于可见固化材料，不声称检查了不可见的聊天内容。

## 2. 实际 normal ELF 的顺序已经核实

读取的正式文件为 `/workspace/scratch/9a14c82de1a3/bin/bench-full-engine-normal`，重新
计算 SHA-256 为 `8c8cb5c1cc8a70685340c944b5b7c488a0cc4c192c8f7d0d7fc493ebecac1775`，与
[BUILD_normal.json](BUILD_normal.json) 一致。该文件不是新的 unlock-order ELF。
本次只运行 `sha256sum`、`nm`、局部 `objdump` 等静态读取。

父 Store `src/store.rs:420–427` 将 distinct shard ID 升序存入 guard Vec。共享的 guard
drop helper 在链接 VMA `0xb8120`，长度 `0xcb`，其普通成功析构循环是：

```text
0xb812c  mov  0x8(%rdi), %rbx       # 当前 Vec 的数据指针
0xb8130  mov  0x10(%rdi), %rax      # 已初始化元素数
0xb8139  lea  0x18(%rbx), %r12
0xb8150  mov  -0x10(%r12), %rdi    # 首次取 data + 8 的 guard 指针
0xb815c  lock xadd %rax, (%rdi)     # rax = -8，普通 exclusive unlock
0xb8163  jne  0xb8174
0xb8174  call 0xdff60               # unlock_exclusive_or_upgradable_slow
0xb8165  add  $0x10, %r12           # 下一项，地址向高处前进
0xb8170  jne  0xb8150
```

因此这是**当前编译产物确定的 forward release**。每一项的 unlock 慢路径先返回，循环
才释放下一项；它不是先清空所有锁字再统一唤醒。`0xb818d` 在全部 guard 处理完后才释放
Vec 缓冲。已审查的 Baseline 与 retirement candidate 的 inline/Vec pair 共享该 helper，调用及原生
旧值释放位置见 [TIMING_ELF.md](TIMING_ELF.md) 和
[TIMING_ELF_EVIDENCE.json](TIMING_ELF_EVIDENCE.json)。

不能将此提升为 Vec 的稳定语言保证。[本次 Rust 1.100.0 对应源码][vec] 第 415–416 行
明确说明 Vec 不保证元素析构顺序。显式 `.into_iter().rev()` 的意义之一正是把意图写成
迭代顺序；新控制实际生成的机器码仍待构建后检查。

实际链接的 parking_lot **0.13.0** 源码进一步明确：

- `raw_rwlock.rs:92–97` 先 `fetch_sub(WRITER_BIT, Release)`，有 parked 标记再进入慢路径。
- `546–558` 的普通慢路径说明 ownership 已释放，最后返回 `TOKEN_NORMAL` 并唤醒 waiter。
- `978–1051` 的 acquire 慢路径会重试、短暂自旋、验证后 parking；普通唤醒需要重新拿锁。

这里没有把普通 Drop 偷换成显式 `unlock_fair`，也没有假设旧版本的自动 eventual fairness。
审查用的实际包为 `parking_lot-0.13.0` / `lock_api-0.5.0`，与本轮锁文件一致。

## 3. 被消除的窗口有精确前提

令 `L < H` 是两个 distinct shard，P 和 Q 都按 `L → H` 获取。P 已在持有两锁时完成全部
发布。forward release 允许以下单一调度：

| 步骤 | P | Q |
|---|---|---|
| 1 | 持有 L、H，完成全部写入 | 在 L 等待 |
| 2 | 释放 L，执行 L 的唤醒路径或被抢占；仍持有 H | 获得 L |
| 3 | 尚未释放 H | 尝试 H，因 P 仍持有而失败；可能自旋或 park |
| 4 | 释放 H | 完成第二次准入后执行 callback |

reverse release 先完成 `drop(H)`，最后完成 `drop(L)`。在**只有同一 shard 集合事务竞争**
且这些正常出口都逆序的条件下，Q 成功获得 L 时，P 已不再持有 H；其他同集合事务又
不能绕过 L 先占 H。因此该特定的“已经获得 L、仍被前驱未释放的 H 阻挡”窗口被消除。
这是释放先后关系的直接结果，与给每个值增添状态、重试 callback 或改变锁策略无关。

这仍不等于“消除两次等待”或“必然提升吞吐”。forward 情况下，Q 可能直到 H 释放后才
被调度；一次 failed acquisition 也可能在停车前就完成。即使消除了 H 的竞争，L 的排队、
自旋、抢占、用户 callback、payload 分配及 destructor 工作都还存在。反向释放还会把
本来可较早开放的 L 延后到 H 的 unlock 慢路径完成，可能不利于只访问 L 的工作。

## 4. 正确性与正常路径的精确范围

相对 retirement Store，新引擎只改两处，生产差分是 **6 行新增、1 行删除**：

```rust
for (_, guard) in locked.into_iter().rev() {
    drop(guard);
}
```

第一处位于 all-Keep 的 `return Ok(result)` 前；第二处替代全部成功发布后的 `drop(locked)`。
第二处循环之后仍按原顺序 `drop(changes)`、`drop(retired_records)`，最后返回 R。
完整差分见 [reverse-normal-release.patch](../unlock-order/reverse-normal-release.patch)。

| 合同 | 源级判断 |
|---|---|
| 获取与去重 | hash、重复 key 检查、升序 distinct shard 获取与 positions 全部不变；重复 shard 仍只拿一次。 |
| 原子发布 | callback 与全部更新仍在所有所需 guard 保护下完成，首次释放之前已发布全部变化；成对观察仍需获取全部相关锁。单独点读不同 key 仍不提供跨调用快照。 |
| FnOnce / 原生值 | callback 次数与返回值完全不变；释放循环只移动 guard/usize，不复制、克隆或触碰 V。 |
| 生命周期 | 所有 guard 释放、guard 容器回收后才析构旧 V/Record；析构仍同步完成，原调用不提前返回。 |
| all-Keep | 现在也显式逆序释放。只改末尾会漏掉该出口，而混合 pair 的 read role 正是 Keep transaction。 |
| N=0 / 单 distinct shard | N=0 进入 Keep 出口并执行空循环；只有一把锁时没有可改变的相对释放顺序。 |
| callback panic / commit Err | 尚未执行任一正常释放循环，仍走原 Vec RAII；不承诺逆序展开，不扩大 staged V/R 的锁外 Drop 保证。 |
| 部分拿锁后展开 | 已获得的 guard 仍由 Vec 负责释放；没有增加 unsafe、forget、手动 set_len 或释放遗漏。 |

普通 guard Drop 不调用用户 K/V destructor。若迭代本身意外展开，拥有剩余 guard 的
IntoIter 仍提供安全 RAII 清理；不能因此宣称它的异常释放也保持逆序。源码审查没有发现
正常路径的所有权、原子性或死锁避免问题，实际编译及既有合同测试尚未执行。

## 5. 必须保留的反例与最小证据标准

### 高 shard 点 writer 是一个足够的反例

P 持有 L/H 并发布后，逆序先释放 H；第三线程 U 仅访问 H，获得 H 并停留在合法 callback
内。P 随后释放 L，Q 获得 L，仍然会被 U 的 H 阻挡。这一个调度就否证“逆序使所有后继
事务不再第二次等待”。部分重叠集合如 `{0,2}` 与 `{1,2}` 也没有共享的第一锁入口。
这些不影响上述同集合、无旁路竞争的狭义判断，但应进入合同/负对照设计。

Keep、callback panic、commit Err 都必须保留。当前实验明确只对正常成功路径作承诺；
若将来要扩大范围，应重新审查统一清理方式，而不是把本实验结果外推到展开路径。

### 什么能证明，什么不能证明

- **一个实际事件见证**即可证明 forward 的特定窗口确实发生：P 已释放 L、仍持有 H；
  Q 已得到 L；Q 因 P 的 H 发生第二次准入失败。如果还要声称第二次 park/wake，需同时
  看到 H 的停车验证与唤醒事件，不能只看到 `lock_exclusive_slow`。
- 测试钩子在第一次释放后暂停 P，可以确定性展示这个合法调度的存在；暂停人为放大
  窗口，它不能作为正式工作负载频率或收益的测量。
- 若正常逆序、只有同一 shard 集合、无其他 H 访问者时还能看到 Q 得到 L 而**前驱 P**
  仍持有 H，该一个反例就否证实现或观测的前提。应先排查未覆盖出口、不同锁地址、
  owner 身份或日志先后，而不是继续宣称已消除窗口。
- 有限执行中没采到 H 等待，不证明 forward 窗口不存在。相反，如果定向真实测量中
  H 二次失败/park 极少，或移除它后完整 CPU/尾延迟仍未改善，就不足以将它解释为本轮
  严重退化的主要根因。阴性对照及全部重复必须保留。

新三控制将同编译、同 trace、同完整路径比较 `baseline=F7`、`retirement=当前退休补丁`、
`candidate=退休补丁+正常出口逆序`。这样可分别观察增量，也能直接观察组合相对 F7 的
净结果。旧 ELF 的倍数不作为新比较的分母；不乘跨 ELF 倍数。有限 panel、每个实际角色
至少 100k 延迟样本、原生析构与 4 KiB 工作都待当前正式矩阵结束后再冻结/执行。

[prior]: https://github.com/nazozero/nazo-state/blob/8250e7456092ccb880f4ef38478255d44b47d9f5/research/minimum-coordination/review/PRIOR_ART.md
[round7]: https://github.com/nazozero/nazo-state/blob/8250e7456092ccb880f4ef38478255d44b47d9f5/research/minimum-coordination/REPORT.zh_CN.md
[vec]: https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/library/alloc/src/vec/mod.rs
