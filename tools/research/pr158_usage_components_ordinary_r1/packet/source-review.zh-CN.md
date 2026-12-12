# 普通内存计量组件候选：源码冻结待验证

此候选独立基于 `9208a473f10795ac6298f92698366687f83a1f9e`，tree `03baf52cab1e29f1b36c6eefd73b2e52612abbb2`。已实际核对其 sole parent 为 3cc，且本包涉及的五个核心/测试文件与 3cc 的 Git blob 全部相同。该源基底的 Lua 生命周期研究仍由主控另行处理；本包不把它视为全服务已经收敛的证明。

目前完成的是源码、格式化、普通场景 oracle、完整私有 index 树与清单冻结。**尚未运行 Rust 编译、测试、产品或性能实验，也没有更新任何 ref。** 新源码不能据此称为可接受的性能改动。原研究的 396 次门禁和真实汇编属于旧候选，不能移用到本候选。

## 表示与运行机制

`usage.rs`、`TableLock`、write/exclusive guard、`Totals::publish` 与历史 peak 发布次序均不改。没有第二份持久 ledger，没有新锁、原子、dirty flag、generation 或查询扫描。

| 原有所有者 | 候选改变 | 普通覆盖/Keep 的影响 |
| --- | --- | --- |
| Heap/Packed `Rows.allocated` | 原两个 usize 继续保存 payload 与 allocated；allocated 扩展为行缓冲区、实际 hash bucket 和可选 Access 的合计 | 原有 body 差量仍在原修改点维护；结构容量不重新计算 |
| Compact 活跃 `Bank.allocated` | 将唯一一份 Footprint 移到 `Compact` 共同层；不在每个 bank 留副本 | getter 无需为取得计数再次选择 Width；真实 key 数仍来自 hash 表 |
| `Deadlines.excess_keys` | 复用同一个 usize，改记 slot Vec、overflow header/buckets 和实际 key boxes 的总拥有字节 | 普通无 TTL 行没有新增初始化；getter 读取已维护的标量 |
| Access 元数据 | 在原启停点集中调整 box/word Vec 的贡献 | observe/modified 的代码与调用次序不变 |

`Table::memory_usage` 和 `Compact::memory_usage` 变为固定计数与实际长度读取，使用普通 `#[inline]`。仍保留 guard 前后快照和比较，不承诺零成本。稳定值覆盖、NX 条件不满足时是否已经消除原 618 字节容量聚合调用，必须由新普通构建 ELF 证明。

## 结构变化的最小边界

`access::insert` 根据 pinned hashbrown 0.17.2 的 `capacity = len + growth_left` 判断该插入是否可能改变物理容量。非满表沿用直接插入。可能增长时进入私有 `insert_growing`；其 `#[inline(never)]` 明确隔开结构分配作用域，避免把该作用域的临时栈状态摊到普通插入上。满表的 tombstone 复用可能最终不分配，但也进入此保守分支；这是需要真实 churn 工作负载检验的成本，而不是保证免费。

结构变化作用域中的 `Resize` 仅为栈上借用，比较实际已安装 bucket/Access word capacity，在退出时对同一所有者的 existing allocated 分量应用差额。只有真实插入可能增长和显式 shrink 使用它。它不持有第二份 Table/MemoryUsage，不访问全局 Totals；正常写入没有查询扫描。

Access box 的大小在启停时计入，rehash 只改变其 word Vec，因此 `Resize` 的前后值不重复计入固定 box header。新行 body 的贡献在实际插入成功后计入；原行覆盖、交换、删除的 Footprint 差量仍留在对应行修改处。

静态复核修正了一处初始化层面的额外成本：最初把配置逻辑集中到 helper 后，重复配置已经启用的 Heap/Packed Access 会先克隆再丢弃一个 Arc。最终候选在同样的原有启停条件下调用 helper，只有确实要建立元数据时才克隆。未执行的第一版冻结保存在 `freeze-candidate-v1/`，不作为待发布候选。

## 所有权守恒清单

| 边界 | 本候选的计数归属与源级核对 |
| --- | --- |
| 同长度 Heap/Packed 覆盖、byte patch | 保留既有原位写法；不重新读取结构容量，不触碰队列编码或 rebound buffer 优化 |
| Heap/Packed 值缓冲区替换 | 仍使用原 body 前后 Footprint 差量；其外的 bank bucket/Access 贡献保留 |
| `Rows::set_heap`、`Rows::put`、`install_heap`、`put_packed` | 统一通过 accounted insertion；先完成 row 安装，再计其 body；可能变化的 bucket/Access 容量单独结算 |
| Snapshot `SharedSlot::insert_slot` | 原直接 hash 插入改走相同机制；SharedSlot 共享 key 的已有非重复收费合同保持不变 |
| 删除、take、extract | 仅去掉离开表的 body；未释放的 buckets/word Vec 仍计入 |
| Access 启停 | box 与实际 word capacity 各计一次；没有重复的 per-bank 配置算法 |
| Access rehash / shrink | 借用同一 Rows/Bank；只结算实际已安装对象的容量，访问标记搬迁逻辑保持原样 |
| Compact widen | 当前 bank 与临时目标分别使用当前贡献和临时局部 Footprint；逐个移出时扣除 source body；成功安装 Width 后才用目标贡献替换当前贡献 |
| Widen 中的 TTL 目录 | 始终属于唯一 `Deadlines`，不会随临时 bank 复制；slot/overflow 的真实容量各自维护 |
| Compact 清空后 shrink | 先释放旧 Width、复位当前贡献，再按原设置重新配置 Access；容量减少仍到原 guard 出口才发布 |
| Slot 新增、复用、clear | 仅实际 Vec 增长计新增 capacity；free-list 复用及 clear 保留原容量计数 |
| Slot repack / idle reclaim | 实际安装/释放 Vec 的位置调整容量；局部临时 Vec 不提前归入当前 Table |
| Overflow 首次创建、插入、删除 | header、实际 bucket 与 owned key bytes 只有唯一贡献；删除最后一键并不自动假设 map 容量已释放 |
| Overflow repack / empty reclaim | map 真正替换后结算 bucket 差额；空 map 释放时扣 header/bucket。此分支本轮仅做静态核对，没有新执行证据 |
| Whole Table take / replace / swap | 计数随 Table 的真实对象移动；原 guard 的 before 快照及发布 owner 不变 |
| Exclusive restore | 使用同一行/结构变化路径及原 TableEdit 发布；正常 restore oracle 覆盖三个 bank 和已成功的更新/删除 |
| 多 owner 历史 peak | 保留原逐 guard 发布顺序；不能以两个 Table 交换的最终净差量代替中间可见总和 |

对既有异常路径，本轮仅审查计数所有权与已安装对象之间的不变量；没有添加或执行异常退出、故障注入或复现场景。源代码中的防御性 RAII 不等于已经证明所有异常下的逻辑状态恢复。既有基线测试正文和完整 CI 均保留，后续完整正确性验收仍不可省略。

## 独立物理 oracle

两臂使用相同的正常操作场景和相同 `memory_tests.rs`。期望内存从真实 hash allocation、Heap `Vec::capacity`、Packed box 长度、Compact 实际外部 box、Access word capacity、slot Vec capacity、overflow header/buckets/每个 key box 独立重建，不调用新缓存来产生期望值。

还保留每一个 Rows/Compact owner 的单独约束，避免不同 bank 的错误相互抵消后总和恰好正确。`Rows::assert_accounting` 和 `Compact::assert_accounting` 的内部适配随表示变化：旧表示核对原 body/overflow-key 贡献；候选核对整个 bank 与独立 deadline owner 的贡献。两者都从当前物理对象重建期望。它们仅在 `cfg(test)` 编译，不加入普通产品布局。

静态脚本逐个比较了 13 个既有测试函数正文：全部原样保留。新增 8 个测试函数均为正常操作：布局记录、稳定覆盖/Keep/NX 条件、成功 restore、整表 take/replace、跨 owner swap、共享 Totals 的逐 guard peak、所有 Compact Width 与 Access 变化、正常 TTL repack/expiry/reclaim。新增场景中没有 `catch_unwind`、主动 `panic!` 或人为改写 deadline 编码。

本轮计划在 full 与去 Search/key-watch 两配置中，各臂执行相同的 12 个正常测试，共 48 次计划执行；先单独运行实际布局测试。**这个子集不是完整正确性验收**，不替换现有 CI，也不构成 WAL、复制、服务协议或异常路径全部通过的声明。

## 正常构建与性能反证要求

取得真实构建后，先比对 Table/Compact/Deadlines/Width/Rows/TableLock/Shard/ByteStore 和 read/write/exclusive guard 的实际大小。若任何持久 owner 或 guard 增长，先报告，不把它藏在对齐内存中。

普通 O3 构建沿用当前已审的服务和五 driver 配方，不能把 O0 门禁 ELF 用于性能结论。需要核对真实编译器、全功能 closure、source/tree、ELF body、函数 frame/text；尤其检查新的结构变化边界是否导致普通更新函数栈或代码增长。仍需 full TCP 与嵌入式稳定写、条件写、churn、容量增长、Access、TTL 等合同下的配对实测。

旧 ledger r2 的 TCP queue8192 CPU 三块双臂不利、TCP4 SET P99 不利等事实继续保留。此候选改变了计数表示与生成代码，不能据此自动归因或取消旧负项。RSS 也必须考虑已存在的同 ELF 文件状态反例，而不是把进程 RSS 差直接解释为 Table 堆分配。

## 可交接文件

- `production.patch`：common 到 candidate 的四个实现文件差异，含上述表示适配所需的 `cfg(test)` per-owner 核对。
- `common-fixture.patch`：9208 到 common 的纯测试辅助与正常场景。
- `source-pins.json`：每文件 bytes/SHA256/Git blob、既有测试正文核验、新测试名单、两棵完整源树。
- `freeze-common/`、`freeze-candidate/`：仅使用私有 index 构造的完整树 pins 与可审阅 GitHub tree payload。未发布。
- `normal-source-preparation.json`：17 条实际源码准备命令的 argv/stdout/stderr/退出码，全部 0；其中只有 Git、Rustfmt 和源冻结脚本。
- `gate-plan.json`：未来正常编译与实际测试的固定合同；当前执行数仍是 0。
