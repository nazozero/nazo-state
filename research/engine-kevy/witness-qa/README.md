# 四 WAL V2 见证独立正确性检验

在接任务时固定了拥有者工作树的 `src`、`Cargo` 和 `tests` 字节。随后在已提交、显式 opt-in 的 `f950cc7cb8c67a755685dc4a8224ab98a52afd95` 上用同一 proof 重新构建。两个版本都完成了全部 18 个断言场景。报告把确认的恢复路径和真实合法旧文件的反例分列。

| 场景 | 实际结果 |
| --- | --- |
| 正常崩溃允许全局序号有洞 | lane 0 的 A（seq 1）只写入真实帧头和部分 payload，调用仍阻在 write 未到 sync。由公开读写锁探针证实不同数据分片的 B 在 lane 1 成功返回（seq 2，`prior[0]=0`）。真实 SIGKILL 后恢复 B=55、A 不存在，清除 A 半尾 |
| 已确认跨 lane A→B | 独立读取 V2 帧，B 的 `prior[0]` 正好命中已同步 A。删除整个 A 尾帧、截成半帧、损坏完整 payload CRC 或见证 trailer CRC、换回真正的较早有效 lane 文件，全部 InvalidData，用户值反序列化 0 次 |
| 已确认记录的中间剪除 | 剪除同 lane 三个真实帧中间的完整帧，其余帧 CRC 验证仍通过。打开拒绝断链，用户值反序列化 0 次 |
| 重开后下一笔继续见证 | 正常重开后，C 读取已恢复 B，并在另一 lane 的记录写入 B 的真实尾序号。删去 B，C 仍在，打开 InvalidData，用户反序列化 0 次 |
| checkpoint 途中真实停止 | 控制 snapshot 已同步，lane 0 真实目录 fsync 成功后 SIGKILL。cutoff=4，四 header base=[4,1,1,1]。重开完整恢复 A、B、OLD。旧 lane 1 的尾可由已发布 cutoff 覆盖。替换成旧合法 control 后，未调用用户解码即拒绝 |
| 中断恢复后新依赖 | C seq 5 的 cross frontier 为 cutoff 4，B' seq 6 的 cross frontier 指向 C=5，本 lane 物理 predecessor 仍为 3。两笔成功后重开恢复。删除当前检查点后的 C 尾，B' 仍在，重开前置拒绝 |
| 共同合法尾消失 | 把 A 和 B 的两个 lane 同时换回相同数据库的合法旧文件。所有 lane 与 A/B 前完全同像，打开成功，A/B 均消失，旧快照仍在 |
| 合法旧文件与序号重用 | 在共同回滚后的目录确认新 A=40、B=41，复用 seq 2/3。把 lane 0 单独换回同身份且具有有效 CRC 的旧 A=10 文件。打开成功并恢复 A=10、B=41。序号见证未绑定该序号对应的内容 |
| 合法对象全局序号重复 | 把同身份的另一条实际历史中 lane 0 换入，其合法 seq 3 与保留 lane 1 的合法 seq 3 重复。打开最终 InvalidData，检查发生在第二遍 merge，已触发用户值反序列化 3 次 |

这些注入使用自有子进程和真实文件，在 Docker/WSL2 Linux overlay 上执行。SIGKILL 和正常返回的真实同步确认均实际观测。人为的替换、剪除和 CRC 破坏用于界定损坏模型，物理掉电未测。负控列的期望现象出现，表示复验复现了边界。 [初始快照收据](initial-proof.json) · [opt-in 收据](optin-proof.json)

## 代码顺序核对

- `src/partitioned_commit.rs` 在本 lane admission mutex 内先取 `last_sequence` 和其它 lane 的 Acquire frontier，再发全局序号，按顺序追加 pending。唯一持有 journal 的 leader 同步已取走的 batch。同步正常返回后，在本 lane mutex 下先 Release 发布 `durable_sequence`，再完成 ticket、唤醒其它提交者。`src/durable.rs` 的变更回调在原数据守卫持有时 append。故同 key 或显式声明依赖的成功后继先获得前者释放的守卫，采样不会漏掉该已同步的提交。跨 lane frontier 是保守观测，可能包含此前已同步的独立提交。
- 恢复打开阶段在本 lane 验证本地前链接和 CRC，收集其他 lane 所需的最高序号，达到真实尾或由控制 snapshot cutoff 覆盖才进入用户 replay。相同 lane 上删掉中间内容会留下后继的前链接来证明相异。对截成半帧的已确认 A，打开 lane 0 时实际先将其从 101 B 修剪为 76 B，等首遍检查其它 lane 时再报缺失前驱。零用户回放允许这种媒体修改。
- checkpoint 在原全分片守卫期间建立 snapshot，确认所有 lane idle，先同步含 cutoff 的控制替换再逐 lane 回收。重开用本 lane 真实物理尾初始化 `last_sequence`，用 `max(尾, cutoff)` 初始化对外 frontier。混合 checkpoint 的新往来同时验证了两个边界。
- 全局唯一性仍在第二遍检查，已回放的用户 codec 副作用无法由打开失败撤回。当前前置校验结论只适用于实测的 CRC、单 lane 断链、缺失前驱和旧 control 边界。独立一致的更早目录无法单靠本地见证证明更新状态曾存在。共同回滚后重新产生的同序号记录还缺少内容身份保证，故这两条反例应明确列为采用边界。

## 复现

Rust 1.100.0、Edition 2024、Python 3、cc、Linux glibc 和 taskset。当前仓库应已有 `f950cc7cb8c67a755685dc4a8224ab98a52afd95`，从根目录执行 `bash research/engine-kevy/witness-qa/replay.sh /path/to/new/stage`。脚本在临时树启用 `nazo-state/worker-wal`，先验证冻结文件，再运行完整 release 测试和 proof。输出 JSON 只留必要的帧序号、见证、摘要和公开观测。 [初始源码](source.sha256) · [opt-in 源码](source-optin.sha256) · [身份及环境](environment.txt)
