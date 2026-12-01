# 提交票据、可见性与恢复顺序

| 阶段 | 冻结源码的顺序 | 实际核验 |
|---|---|---|
| 准入与票据 | 写操作先保护它声明的分片。完成用户决策、序列化后，提交者在互斥锁内检查健康，用 checked_add 分配有序 u64 票据并将本次帧入队。票据耗尽返回错误，不回绕。 | 工作区测到票据耗尽时 WAL 不变、多个独立写入各重放一次。 |
| 共享同步与发布 | 拿到 Journal 的调用者在锁内取当前整队及其最高票号，放开提交锁后逐条写入独立帧；一批共用一次 sync_data。成功后才更新已完成票号并唤醒等待者。等待者须检查健康及自己的票据；每个写者在提交成功后才发布分片状态。后来入队者还有自己的屏障。 | 同时排队的独立调用共享真实同步；持住 fdatasync 时网络连接没有提前出现 OK，释放后才收到 OK，重新打开可见。 |
| I/O 失败及 unwind | 错误在完成票号推进前设置失败标志并清空等待队列，唤醒所有跟随者。持有 Journal 的领导者 unwind 时，Drop 将 Journal 归还、设置相同故障状态并唤醒。物理写入可能已经完成，收到 Err 的第一条允许出现在恢复结果中。 | 真实只读 fd 写失败、领导者 unwind、同步成功后注入 EIO、错误后缀被抑制均有测试。持续失败后新调用 fail closed；已在途的用户写回调另见原生报告。 |
| Checkpoint | 按分片号递增取得**全部写锁**，采一次时间，序列化所有活值及绝对期限，持有分片锁进入提交器。临时文件写 magic 和完整快照帧，sync_all 临时文件、rename 替换 WAL、sync_all 父目录，最后切换句柄。锁顺序始终先分片、后提交器。 | 真实 SIGKILL 或 EIO 分别切在临时文件同步、rename、目录同步边界；已确认事务均可重开。普通 checkpoint 阻塞写者，时间、临时字节和峰值内存随驻留数据量变化。 |
| 打开及重放 | 重新同步规范化的祖先目录。取得唯一目录锁后按 WAL 文件顺序检查 magic、长度及反码、CRC 和解码；只截除不完整尾帧，完整的损坏帧拒绝打开。成功返回 handle 前同步 WAL 和所在目录。重放整帧的解码先于替换旧对象。 | 截断尾帧可续写，损坏帧和解码失败保留 WAL；重复打开、目录 fsync 失败后重试、新进程锁释放均有正负控制。非 Clone 排他对象的重复解码另有真实文件锁反例。 |

生产源码见 [commit.rs](https://github.com/nazozero/nazo-state/blob/ce9613752e4dcde5eaca050302e612e53300a7e2/src/commit.rs)、[journal.rs](https://github.com/nazozero/nazo-state/blob/ce9613752e4dcde5eaca050302e612e53300a7e2/src/journal.rs) 和 [durable.rs](https://github.com/nazozero/nazo-state/blob/ce9613752e4dcde5eaca050302e612e53300a7e2/src/durable.rs)。逐项结果见 [冻结测试收据](../gates/workspace-debug.log)、[目录同步故障收据](../gates/directory-sync.json)、[故障与对象重建报告](REPORT.md)、[跨引擎逐 ACK 与恢复值复算](../gates/cross-engine/verified.json)。

该锁序审查覆盖库内正常路径。事务用户回调、序列化器、Hash/Eq 与析构若重入同一 Store，超出文档的调用条件。内核与设备兑现成功同步的能力属于部署条件；进程终止仍保有内核缓存，无法替设备掉电测试作证。
