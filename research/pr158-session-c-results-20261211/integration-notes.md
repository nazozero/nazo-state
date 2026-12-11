# C 的集成接合点与参数目录研究

这是只读源码审查，与首轮真实性能结果分开。没有为本文件执行新构建、服务负载或大内存实验。

## 已推送候选的精确提交链

各项互不依赖，当前采用状态以本目录结果和后续定向复验为准。

| 候选 | 完整提交链 | 集成约束 |
| --- | --- | --- |
| Tracking completion | `4089708b5a3a114181e3151c6bb307414c7e2b89` → `9e426c48db70d85ffaf9a74dccb7d412cedb6b8c` | 前者是相同共同oracle，不能只取后者而遗漏14项新增测试 |
| Header | `e1df96cf1cca4562b34f7c2e5a8e238e9f177c08` → `f6b5e43d8d6f1500807c8bca7a4635d2a0c64f61` | f6仅修测试lint；生产函数保持e1字节 |
| Array | `f8b1f20333d3e535996a6b93324d32ba67ac94cd` | 两项真实短写/边界测试随生产函数保留 |

基于精确 PR `957537d3`、A `65b93f999e632c67441a6aae459b8aa79e144e9a`、D `dcfbaac8f9f18499645a60396aab76def0778aed` 的逐文件审查，没有发现三项 C 生产函数与这些改动直接覆盖同一实现。A的`resp::command`、D的`unknown_command` cfg与C的`resp::header`位置分离；A/D在`lib.rs`的owner和Lua分支与`send_large_array`分离。D在`tracking.rs`前部的budget cfg与C末尾completion分离。这不能替代最终合成树编译及运行。

### Lua 关闭时只排除一个专属 oracle

`client/tracking/completion_tests.rs::completion_script_consumes_choice_after_nested_reads_before_next_command`无条件执行`EVAL_RO`。在D已引入真实`lua`feature的合成树中，仅给这一项加`#[cfg(feature = "lua")]`，其余13项仍须在no-Lua实际执行。C独立3207分支尚无该feature，因此没有提前加入无效cfg，也不能gate整个测试模块。

真实Lua worker的`EVAL_RO → 下一条GET` one-shot CACHING与invalidation顺序，继续用C的TCP fixture验证；内部Embedded oracle不能替代线程交接。要保留整条Connection经mpsc/Completions mutex移交及配置在完成前发布的顺序。不要将C的提前返回扩展到`closed`、`Read::finish`或`Hub::complete`。

合成后需运行完整功能correctness/release、C的header/array/tracking测试、no-Lua的13项tracking及现有网络fixture。写入ACK恢复可与A的合成头持久化门复用。各自3207上收益不能相乘成合成头收益，合成头的最终性能由A独立验收。

源码清单冲突应对完整合成的受跟踪文件集合核对；不能选某一侧整份旧manifest，也不能在稀疏工作树直接freeze而删掉未检出的其他会话条目。

## 未实施的统一u32 span目录

考虑过将`Args`/`Decoder`中`(usize,usize)`跨度目录从64位平台的16B缩至8B。结论是：**不能仅由网络MAX_FRAME机械推导所有内部Args均有32位界，本轮不实施这一第四候选。**

3207常量为`MAX_BULK=64MiB`、`MAX_FRAME=MAX_BULK+64KiB`、`MAX_COMMAND_ARGS=1<<20`。以下是源码不变量，未执行超过4GiB的内存反例。

| 入口 | 实际约束 | 结果 |
| --- | --- | --- |
| TCP receive/read_group_tail、collect共享目录 | 接收缓冲绝对长度≤MAX_FRAME，消费前缀会压缩；group窗口有REPLY_BATCH界 | 有充分32位界，但须保留已有共享目录 |
| Inline与ACL inline | MAX_LINE=64KiB，转义结果不长于原行 | 有界 |
| Embedded command/request | 每参数≤MAX_BULK、累计payload≤MAX_FRAME；request只接受一帧 | 接受的请求有界 |
| Lua arguments | 累计payload≤MAX_FRAME | 有界，但BudgetBuffer按元素大小计费 |
| Transaction::queue | data+span元数据+Command计入QUEUE_BYTES=MAX_FRAME | 有界，但类型变化会改变入队拒绝位置 |
| Search/TS cluster dispatch | payload+span reservation≤2×MAX_FRAME | 有界，但改变pending admission边界 |
| Replication follower/primary | follower接收缓冲≤MAX_FRAME，primary feedback≤8192B | 有界 |
| Memory eviction内部DEL | 从原生ByteStore取得真实键后直接构造Args，无协议长度检查 | **不能证明统一u32安全** |
| Search catalog expiry内部FT.DROPINDEX | 正常服务保存有MAX_BULK界，但底层stored catalog reload无同一长度检查 | 不能仅由正常FT.CREATE路径推及所有恢复来源 |

明确的阻断入口是`memory_controls.rs::admit_inner`：从`eviction_candidates`取得键，经`replication::primary::unpack`后拼接`DEL`与完整键，直接用`[(0,3),(3,command.len())]`调用`Args::from_spans`。底层公开ByteStore写入与`byte_memory/table.rs::Packed::new`使用usize地址空间约束，没有统一32位键长限制。原生预装长键→同一ByteStore上的EmbeddedCommands→淘汰→内部Args在源码上可达。直接`as u32`会截断；改为转换失败则引入新的原生限制。这里没有运行超大分配，不称作已实测产品故障。

事务、Search/TS pending和Lua预算都使用span实际大小计费；缩窄会改变客户端可观察的资源拒绝边界。`Decoder::consumed`按目录容量字节数决定idle释放，缩窄后保留的span数量也会变化，不能直接写成驻留减半。保持旧逻辑计费需要单独设计，不应隐含在全局类型替换中。

应继承的旧成果包括`8d419fc81d4e6db42900d7b2cbfc63ee85fc7970`的持久化命令组共用RESP参数目录，以及`756b20a68fa31025ba6e5c6ca990fc7f0badc604`的Args跨CGU访问器inline。旧Write-group INCR P64诊断malloc197→134同时realloc约8→13，Sync/尾延迟没有一致改善；旧inline也没有独立归因收益。本轮没有把它们重复计为新优化。

未在已读文本与相关提交中找到完成的统一u32 span实验，但没有遍历全部历史二进制归档，故不声称整个仓库历史绝对不存在。
