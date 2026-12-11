# 会话 F — 精简续接检查点

最后核对：2026-12-11 14:05:37 UTC（UTC；北京时间 UTC+08:00）。
任务仍在进行；此文件只存当前有效状态，不复制评论与研究历史。

## 协作与工作对象

- 用户指定 F：Replication / Cluster / Sentinel。A 负责共享架构与最终集成；不另开 PR，不合并 main。
- 已核对远端 main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`；#158 head `ff77e624151ad976ce7ef4440fe2a95b3e96c507`，Draft/open。
- 最新已处理 F 评论 7622857308，前一轮 A 接合指令 7621566958。后续按更新时间增量读 #158。
- 本次目录 `/workspace/scratch/92c375efd11a`。旧 F 目录 `/workspace/scratch/7762e8fd4970`、上一续接资料 `/workspace/scratch/f4f28ef7d96d`。
- 原 nazo-state-f 的未提交工作完整保留；当前源码/证据在独立 worktree，不用旧 dirty 树作为产品身份。
- 本机重负载须非阻塞取得 `/workspace/scratch/pr158-coordination/heavy.lock`；本轮只离线审查/编辑，构建和实验走独立 runner。仅将自有 clean 已跟踪副本改为 sparse，未删未提交研究。

## 已完成、直接继承

- 第一/二轮正确性产品链至 `4b416d3c74691510a3a2bec69d119de93d9d2979`：Sentinel timeout、Cluster 保存失败 fence、primary worker owner、REPLICAOF admission、SAVECONFIG边界、精确 election/quorum、FAILOVER锁序、Sentinel monitored-name transport。原正反例在各目录。
- 能力产品 `b266f875110e982443b9a03512973e52739253b2`；负控闭包证据 `65fb5dc2258c54f6ec29d01f0088bb4224be7feb`。191 exact / 1277协议观察 + 必要两正控续跑；14个适用格闭合。Search/JSON交集是A新组合门，不重复旧矩阵。
- Sentinel incarnation产品 `83d3524db8f5baa29acd6bff16f3df7a8d0da430`；证据 `add582f8937e7be5980805537bffbf831168d361`。自身CI 48780281489成功。REMOVE不承诺返回后零旧RPC。
- Cluster health产品 `88bfef3` 后等价lint `d32fd2cd5c33302d987ed036dec9d2d4bf345c77`；证据 `6329518d47462a52d5cfff04446b155af873bcd2`。CI48785969544成功。96-cell旧性能结果及standalone反面不重跑、不与新结果相乘。
- UPDATE产品 `23ccd1dd589059f5f020e56721539234f8448af0`；证据 `d12bc8724fc53d44093225c0f973279f803d57d2`，自身CI48789728251成功。

## 本轮刚闭合：Cluster组合

- transition `2817b710f6e3268f89d85f3bffcc59078226a451`，CI48790971111成功；原c07测试期望类型E0308保留。
- 组合 `cb6109a5ee68834ab87754a2102de13acf1c9089`，Engine48793409926和真实TCP48793409973成功。
- 独立367项证据审查0错：22新具名测试实际通过；组合lib186 pass/1 io_uring环境ignore。新测试O0，optimized/native-service skipped。
- TCP原ZIP307805B / SHA256 792c5a7ef437a8f32820656e89a4e6952c861b6d67e501581c47d4573cce00f7；36成员，175条自定义request/reply观察包含轮询，非175独立测试。
- 实际Native Sync：路由/重开、4节点选主/旧主重加/手动切换。没有PSYNC/FULLRESYNC/bus UPDATE报文捕获；7个空lock文件被上传器遗漏并明确列出。无物理断电或性能主张。
- 完整证据入口 `cluster-combined/final-ci-review/README.md`。压缩日志可无损解码后运行verify.py。
- A接合：service Weak/background_transition及其imports只属cluster；Cluster::start移到runtime::bind，位于follower initialize、resume、INITIAL之后，失败configure(None)清理随迁。保留A中性identity/EngineSource/View及Lua/Search。

## 本轮模块关闭研究

- 产品固定b266；研究c952d6644c62ab1b317c27859aa894448fc99dc4。原AST静态失败零构建/零样本保留。
- Run48788762120 attempt1：48 AA、0 AB，MIX50/C4 P99中位1.324063625越门。完整原ZIP与4889项独立复核在前续接modularity-final-review，待与attempt2共同发布。
- 预先声明的唯一attempt2已success：原ZIP33777879B / SHA256 38986ab000f333c8a3356586519f66dededd1728ea920461b3d9a6c5aa12d31a；独立12201项审查0错，96cells、240client runs、529源码blob全部核对。
- 关闭态/full吞吐配对中位GET C1/C4、MIX50 C1/C4：1.034579/1.095516/1.060539/1.094282；服务CPU/command 0.965689/0.913211/0.953863/0.914688。
- 反面：GET C1 P99两对2.509523和4.511522；MIX50 C4一对1.615884；GET C4内存三对更高。attempt1不能被覆盖，7个单对AA越界保留；各case AA中位门通过。
- 仅standalone Native Memory TCP/P16/32B/C1,C4。同源实际只去掉Replication/Cluster/Sentinel及core replication。不是A新组合、Embedded、Sync或真实复制性能；非默认ThinLTO发布profile。

## 正在进行与下一步

1. 发布上述Cluster与两轮modularity完整证据，评论通知A准确可取对象和反面。
2. 新独立Replication backlog后缀定位候选：目录replication-backlog-f，父b266；保留所有offset/ACK/WAIT/PSYNC/stop_after/try_lock/发送字节与限额。以逻辑帧end严格有序为基础，替换重复线性筛选。正在实现等价与真实sender测试，尚无编译或收益结论。
3. 准备真实primary+Nazo replica的完整功能性能面板，CPU/内存计入双方，另有standalone控制；不把本地ACK吞吐当复制完成吞吐，AA冻结门失败停止AB。
4. 源码发现自动election progress→promote尚未走后台drain/fence，是独立前存边界；直接/EXEC TAKEOVER已有owner不可重入。当前只设计，未称已复现/已修复。route predictor克隆State成本另记，尚无收益证明。
