# 第十轮继承与接收基线

本轮公开父检查点是 F8 `cb6b816923bd6f074599e7eda7afed3dea2df7d5`。
接收生产源采用 F9 本地最终 `0315067ab2db031e88f5e73a81ff8d7a663ae543` 的 src/tests/README，完整保留 Q 显式容量回收 API 与 T 原地期限更新 API。
F9 的历史实验和报告不复制到本分支；其本地发布状态仍为未成功发布，本轮不将它描述为远端可取得的 commit。

已恢复而不重复运行：

- P9 `4be945cf1aa7582beda3d85eb3cf57524eda709a`，330/330。一次性前缀释放未获通用采用。
- F9 本地 `0315067`。事务 outline 108 观察未获采用；396 hash/owner 观察仅限其各自合同，生产未替换默认 hasher。
- U9 `8b6db7ed8535135e0b1b342f76215fc071202954`，84/84。历史 memory mixed20 没有 tx/CP/WAL；具体新首发延迟在 API 前，不能给旧44ms唯一归因。
- T `e22c17046d0b2ab455f8aa9f027d6c95c98379e7`。仅期限 API 继承；lazy transaction clock 已有 C1/C2 组合反例，不重做。
- Q `f6984cd08bf5387dfc841ed2261ed03a1794c4e6`。只保留显式 shrink API；退休过滤未采用。
- S9 `3c2654717879c3f3565288e85cf4969f7d517790`。保持原 WAL/commit 实现。

本轮独立检查：普通 read 没有事务 guard Vec、排序、全分片锁、无TTL时钟，也没有全局事务注册。事务只锁声明键涉及的分片。逻辑无冲突不等于 inline HashTable 的物理可安全并行；任意插入/删除可能移动同分片的原生对象。

新假说只涉及显式只读多键调用：旧 `transaction` 的 FnOnce callback 可能写任一声明键，因而调用前必须保留写能力。一个只接受只读 callback 的 `read_many` 能用共享锁观察同一快照，不需要改动 ordinary read、write transaction、WAL 或原生回收协议。无只读多键调用的负载是必须保留的控制，不声称该API能解释或修复其尾部。
