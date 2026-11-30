# 单 sync owner 的 WAL pipeline：本轮收束

**建议本轮不再开新的设备门。** 将 append 与唯一 sync owner 分开，是可以保持
现有持久语义的具体路线；现有数据却不足以支持在 S1、S2 负结果之后立即继续这一
实验。本轮应补齐已经承诺的长尾证据，固定负结果给 F。此判断没有新增代码或试验，
也没有改变 S2 停止规则。

## 它能够减少什么协调

保留一个按帧顺序写入的 append owner，另有唯一 sync owner。后续完整帧可在前一
sync 尚未返回时写入页缓存。sync owner 取得资格时，在状态锁内捕获当时已经完整
写出的 `written_through`，随后调用 sync；成功分类后仅将该捕获前沿推进为
`completed`。下一任 sync owner 必须在本次结果分类之后接任。

因为同一时刻只有一个 sync 错误消费者，而且交接晚于成功/失败分类，这个协议不
需要 S1 的多个同步结果 drain 屏障。一个 sync 开始时可以覆盖多个已经写完的帧，
因此也能保留 group commit 的持久确认摊销。跨分片事务依旧一个完整帧、原分片锁
持有到持久确认后再发布；不需要 2PC 或分区日志。

但前一次 sync **可能**顺带写回后来的帧，不是后续 ticket 的 ACK 依据。只要后续
帧不在 sync 开始前捕获的完整前沿内，就需要下一次覆盖其前沿的成功 sync。下一次
可能不再产生设备 I/O，仍不能省略该确认调用。成熟 pipeline 的概念并没有提供
“凭可能被顺带刷出而提前确认”的例外。

## 不能省掉的失败边界

append owner 只在完整帧写成后推进 written_through；短写、write error 或 panic
必须使 journal 和协调器 fail-stop，不能让后续 writer 越过一个部分帧继续追加。
sync owner 在错误/异常时同样先 poison、唤醒等待者，再交出任何资格；成功结果与
前沿发布也必须在交接前完成。恢复继续使用既有完整帧、CRC、顺序和尾部处理规则，
不借 pipeline 改变可回放前缀。

checkpoint 必须等 append owner、sync owner 和已排队请求全部静止后再截取切面，
替换 inode 后更新同步句柄。已有“取得全部分片锁”的公共路径可以提供外部切面，
内部状态检查和异常唤醒仍不可省。拆分 owner 并不意味着可以放开这些条件。

## 当前证据为何不足以追加一轮

S1 基线诊断中，一个串行 sync 的墙时占完整测量窗口约 0.92；S2 同期基线的三轮
平均在途 sync 为 0.926588、0.933720、0.904339，单 owner 下也就是窗口内的 sync
占用比例。来源分别是 `evidence/sync-diagnostic-v1/rows.json` 与
`evidence/sync-epoch-two-v1/rows.json`。

**在 sync 本身耗时和批次行为不变这个条件下**，即便把所有 sync 之外的工作都
完美隐藏，0.92 对应的加速上界也只是约 `1 / 0.92 = 1.087`。append 只是其余约
8% 中的一部分，实际可隐藏部分还小于这个粗上界。新 owner 交接、前沿维护、唤醒
及错误路径还会增加成本。它不能仅凭“采用成熟 pipeline”就解释原先较大的吞吐
差距。

这不是 pipeline 的绝对物理上界：提前进入页缓存的帧可能改变下一次 sync 的
I/O 成本，批次也可能变化。但当前没有 append 时间分解，也没有证明“必要的后续
sync 经常已无 I/O”的目标设备证据。正因为这一额外收益只是待验证假设，不能把
它算进现有结论。原设备门是并行 sync 对比，不能作为唯一 sync owner pipeline 的
实测支持。

[RocksDB 的官方 pipeline 说明](https://github.com/meta/rocksdb/wiki/Pipelined-Write)
把 WAL 与 memtable 阶段解耦，其报告配置与本任务的同步设备占比不同；它证明路线
成熟，不证明这里有同样收益。更完整的成熟方案比较和来源见
[ARCHITECTURE.md](ARCHITECTURE.md)。

因此，当前明确选择是**收束这一轮**。这不宣称 pipeline 永远无效，也不把 S1/S2
失败扩展成所有单 WAL 优化不可能；它只表示已有数据没有给出一项必须继续的低成本
正向设备门。F 得到当前源码、设备门、两次负结果及上述安全前沿推导，能够据此决定
未来独立研究的条件，而本轮不再追逐未经证明的路径。
