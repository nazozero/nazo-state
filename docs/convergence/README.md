# #42 最终收敛检查点

此处记录 #42 冻结时的实现与测试范围。该版本沿用 F9 的默认设置、原生存储和写入路径。独立性能验收、最终审计和物理掉电测试当时尚未完成。当前版本的保证见[可靠性说明](../operations/reliability.md)。

## 保留的最小实现

| 内容 | 来源与边界 |
|---|---|
| Inline SwissTable、native ownership、resident hash、惰性插入 | 保留 Baseline；没有替换为 ExactVec 或 Box 结构 |
| RandomState；普通查询一次 hash | 安全默认不变；prepared 是显式独立 API |
| 事务首轮定位复用；结构变化后失效重查 | F7；完整锁集、FnOnce、TTL 观察和发布顺序保留 |
| 每分片保守原子 TTL 摘要 | F7；精确 deadline 仍是语义依据 |
| 占用键拒收值锁外同步析构 | P7/F7；调用等待 Drop 完成 |
| Change 数组退休复用；仅真实删除分配退休容器 | F8/F9；沿用现有基线，不追认全面性能晋级 |
| 显式 shrink_to_fit | Q8/F9；非自动维护，保留 regrowth 成本 |
| live 值原地 set_expiration | T/F9；不克隆、不复活；durable 完整同步后发布 |

生产输入继承 F9 本地 `0315067ab2db031e88f5e73a81ff8d7a663ae543`，
与 CNB F9 `654e70c37ac40510df6896f233d74a3d3f445719` 八输入一致。
最终候选源码摘要、目录同步正确性修复及未使用依赖 feature 删除另行固定，不把旧数字赋给新 ELF。

## 清理与保留

旧 experiments、重复 baseline 引擎、旧矩阵与自动诊断工作流退出活动树。
旧文件仍在 main 固定提交、研究分支及原始本地归档中；没有重写历史、
删除研究分支或改写原始结果。官方竞品比较收敛到 acceptance 一个入口。

不采用 ExactVec/legacy Fx 默认替换、强制 inline、事务 outline、
P8 reverse-release、P9 prefix-release、P10 read_many、U8/U9 checkpoint、
S writev/PreparedFrame 组合和 Q 默认退休过滤。局部正例与完整路径反例
一起保留。以后只有可重复、可归因的真实问题才能触发一个最小修复。

## 交付入口

- [继承和证据](INHERITANCE.md)
- [生产语义与安全审查](AUDIT.md)
- [验证步骤与历史结果](HANDOFF.md)
- [语义合同](../milestones/native-semantics.md)与[实现说明](../architecture/engine-design.md)
- [历史性能结论及边界](../performance/results.md)
- [可执行验收入口](https://github.com/nazozero/nazo-state/blob/e4eec39fc7a26b50b28a7426cb71bdc536774bb4/acceptance/README.md)

未运行、无法取得或证据不足的门保持 pending/unknown，不自动变成通过。
