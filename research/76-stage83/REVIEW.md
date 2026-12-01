# 复核交接

## 最小回退复现

- Sync 单连接、1B 热小工作集、Pipeline32 GET，在两版服务上分别启动独立进程。主吞吐进程每臂每轮 262,144 条，独立尾延迟进程每臂每轮 100,000 个完整批次。并排保留吞吐、CPU 和批次样本。最小计划见 sync/pipeline-tail-plan.json 与 sync/reads-v2-plan.json。按 [Sync 复现](sync/README.md) 的命令运行。P99.9 回退发生在独立批次计时组。四调用者的逐请求 GET 不呈现相同排序。
- Memory 64B 单调用者 GET 与 4 KiB 四调用者 Pipeline32 GET。使用 [Memory 复现](memory/REPRODUCE_MEMORY.md) 的相同客户端和完整五轮。前者重查请求尾部，后者优先重查无逐笔计时容量。两种 pass 的排序改变保留在各自轨迹。不把时钟常数从一个实验的尾延迟减去。
- 原生普通命中、覆盖和 safely-live TTL 的角色尾延迟保留在 [原生逐轮](native/native-paired.tsv)。已知 guest 绝对吞吐可在不同轮次大幅变化。后续审查相同配对的进程时间、就绪抢占及内存，而不预先假定缓存、编译器或调度根因。

Sync GET 和单键 EXISTS 均调用普通 DurableStore::read。动态快照只在多键请求有至少两个不同键时执行；它不能被当成单键复验的已证实根因。cnb-igu 的独立 size/nm 对照为 text 1,525,740 → 547,922 B，exists_n 相关符号 124 → 0。体积减小与普通请求延迟是两个观测。同步写的 AOF 允许多个已准备响应共享实际刷新机会，现有测量并未逐笔统计同步屏障次数；不能用这一机制解释精确倍数或证明故障语义等价。

## 独立正确性边界

V 在同一 ce961375 上固定了泛型 Sync 独占资源值在 TTL 更新后的恢复反例，并独立通过了限定字节服务的本轮正确性检查。该结论属于 V 的审计，不属于本轮性能面板。正常替换、全值校验和干净重开只支持对应的性能合同，无法消除 V 的反例或代替 U 的长期稳定性验收。[V 正确性检查点](https://github.com/nazozero/nazo-state/blob/43ab6b5fb549203276da8fa051780f8274ca4fb0/research/77-independent-audit/CORRECTNESS.md)
