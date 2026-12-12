# active effect begin 的 metadata panic 恢复缺口

状态：基于真实 `d99565f4b2d8b5b09371f5dc658427fe01b2c6f0` 源码的审计发现，尚未编译或运行复现。A2 `3f370a2079952c1811be8b6d55cfa33599183041` 保留了同一顺序，未把此正确性修复混入表示优化。

## 失效顺序

`replication/effects.rs::Command::begin_enabled(true)` 依次执行：

1. 建立或继承 Owner。
2. 将 CURRENT.keys 替换为空集合、取出 CURRENT.replacement，放入局部 previous 元组。
3. 构造局部 absent 集合，对 verbatim 命令调用 Engine::replication_entry 观察声明 key。
4. 最后才构造带 Drop 的 Command（A2 中为 ActiveCommand）。

如果第 3 步的 Engine metadata 调用 panic，第 4 步尚未发生。栈上的 Owner 会还原 owner，但 previous 只是普通元组，会销毁保存的外层 keys/replacement；没有 Command::drop 将它们放回 CURRENT。CURRENT 会残留新的空 collector 和 None replacement。真实嵌套场景会丢掉外层已经接受的 coverage/canonical frame；根场景也会泄露 collecting=true 的上下文。

这与 metadata 返回 io::Error 不同：当前返回错误被 unwrap_or(false) 处理，构造仍会完成。修复不能把正常 metadata 错误改成命令失败，也不能改变 key 观察不得触发 lazy expiry 的合同。

## 最小独立正确性候选

保持 Owner、CURRENT 替换及 absent 初始化的原次序；在第一次可能调用 Engine 之前，把 previous/owner/absent 放入完整的恢复 guard。随后通过 guard.absent 执行原声明 key 观察循环，最后返回该 guard。

不需要在生产代码中 catch_unwind，不增加 TLS，也不需要改变 metadata 返回错误策略。这个构造位置的调整使所有后续异常都拥有同一个 Drop 恢复路径。它可能改变生成代码和 drop flags，仍需独立验证，不应事后把其成本或收益归给 A2。

## 最小反例

复用 A2 oracle 中已有的严格 Probe Engine fixture，增加一次性的 entry_panic 注入，不新增另一份 Engine 实现：

- 根场景：保存空 CURRENT 快照；让首次 active SET 的 replication_entry panic；catch_unwind 后检查 owner=0、keys=None、replacement=None。
- 嵌套场景：先完整构造真实 active 外层，写入 outer-before 并设置 canonical replacement；仅在内层 SET 的 begin metadata 观察时注入 panic；catch 后检查整个 CURRENT 快照等于外层快照；再写 outer-after 并完成外层，要求 exact frame、两个 key 的 coverage 与原 owner 均保留。
- metadata io::Error 控制组：错误本身不 panic，不把正常旧行为改成失败；内层构造及 drop 仍恢复外层。

该反例预期在未修复父版失败，修复后通过；它是正确性回归测试，不能假称父版同 oracle 已通过。先独立验证与提交正确性候选，再决定如何将 A2 表示重构重放在修复后的父版。
