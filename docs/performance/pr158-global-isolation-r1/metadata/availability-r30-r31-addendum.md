# Metadata 正常正文缓存可用性补记

原冻结报告及全部测量保持不变。R26/R28 之后又发生了两次已完成回收：R30 在完整正文核对后删除两臂全部 **10 个 normal gzip，共 398,821,301 B**；R31 删除两份已闭环 Native 裸 ELF，共 **101,930,280 B**。本次实际检查上述 12 条路径均不存在。原 raw 测量、日志、CSV、源码、语义证据与正常构建审计仍保留。

R29 的准备错误把压缩存储大小用于正文大小比较；主控报告首个比较拒绝、exit1。实际回执 `complete=false` 且删除清单为空，不能算已回收，也没有覆盖该失败记录。

R30 当时实际核对远端 artifact `16609940174` / `16609720458` 未过期。后续需要 ELF 时须重取相同 artifact 并核验记录的 SHA；不保证永久可取，也不能恢复原计时 inode/页驻留状态。本次只读取小回执和检查路径，没有重读正文或修改性能值。

- [完整回收补记与 SHA](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-report/availability-r30-r31-addendum.json)
- [R29 未完成回执](sandbox:/workspace/scratch/9b095fa4a08b/artifact-space-recovery-r29.json)
- [R30 回执](sandbox:/workspace/scratch/9b095fa4a08b/artifact-space-recovery-r30.json)
- [R31 回执](sandbox:/workspace/scratch/9b095fa4a08b/artifact-space-recovery-r31.json)
