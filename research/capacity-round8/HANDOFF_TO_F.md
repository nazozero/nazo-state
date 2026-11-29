# Q8 → F / #42：独立显式容量 API，保留退休默认

## 接收边界

固定基线 F7：`ac8f72426d1563c524b933df5c50b9980f461033`。
继承 Q7 `934fb464bcb800d6c4445d6ec83d191ff4fdcc5e`、P7
`8250e7456092ccb880f4ef38478255d44b47d9f5`，没有重跑其完成矩阵。
本轮公开测量源：`77c844da8009131f89fba02628f563c28c0d0503`。
草稿 [PR #57](https://github.com/nazozero/nazo-state/pull/57) 只以 F7 分支为base，
没有改F当前活跃分支或main。后续报告提交不替换测量源码身份。

**当前交付生产源码已撤回退休候选，只剩24行显式API。** 原测量仍绑定77c844da组合实现；精确新旧身份见[DELIVERY_SOURCE.json](audit/DELIVERY_SOURCE.json)。

**采集封存于253/342，不能称完整计划通过。** 190/190普通生命周期计时齐；独立延迟63/114、正式census0/38。第二次等待工具取消后接续会话消失，按既定停止条件没有再次恢复。原manifest/506个raw保留，未补造source_after；原182的最多一次未归档尝试仍披露。

## 分开接收显式能力与研究候选

建议F独立审议 [24行显式容量补丁](adoption/explicit-capacity.patch)，保留原F7退休默认。
[一行退休候选](adoption/retirement-candidate.patch) 已删除真实机器工作，但完整周期和普通
路径有反向结果，当前不建议默认晋级；不为挽救它增加按类型/大小/密度切换的策略。
原 [25行组合补丁](adoption/minimal-storage.patch) 继续用于重建实际测量源码，不能当作
一揽子采用建议。

24行补丁已经在独立CI中从固定F7干净应用，核对两个生产文件SHA，并运行既有完整测试：
fmt、strict Clippy、debug/release各62 tests +2 doctests通过，3个subprocess入口按设计ignored。
证据：[API_ONLY_CI.json](audit/API_ONLY_CI.json)、[CI运行](https://github.com/nazozero/nazo-state/actions/runs/46293064512)。
该CI没有计时。所有本轮已采集时间/几何数字仍对应原组合ELF；同一Q8 retain/shrink对照说明显式
调用维护的权衡，不能改名为一个新maintenance-only二进制的测量结果。

## 实际被测的组合生产差异

[minimal-storage.patch](adoption/minimal-storage.patch) 对F7干净适用：
Store +14行、DurableStore +11行，总计25行（11行代码、12行文档、2行空白），零删除。
普通read/write/transactions的源码、Record字段、Hashed查找与惰性插入保持原样。

1. sweep的退休Vec只保留需要析构的 `(K,V)`；no-Drop单态化完全省去退休数组。
   有Drop的Key/Value仍解锁后Key→Value同步析构，调用不会提前完成。
2. 显式逐shard `shrink_to_fit`，调用成熟HashTable算法和resident cached hash。
   DurableStore仅按既有维护方法做healthy检查。没有自动策略、默认缩容、后台任务或WAL记录。

这两项变化无需接收研究harness或整份历史报告。若F的活跃分支已与F7不同，应先核对
这两个方法的上下文，不把“对F7干净应用”当作对任何新头的整合保证。
另已在独立临时目录核对F固定新头`9e9b16ff332ddf2f3f1a992a30137ff608fb881c`：
原24行补丁无需适配即可应用，移除两个新增方法后原文件逐字节不变；F既有事务/并发修改均保留。
见 [F_CURRENT_CONTEXT.md](audit/F_CURRENT_CONTEXT.md)。这是源码上下文核对，没有对该新头另跑测试或计时。
不要为了这一交付改变已验证的Inline SwissTable、原生所有权、Resident Hash或lazy insertion。

## 已完成的正确性与机器码门

- 8个新增风险测试：3个退休/Drop、3个内部容量/Hash/TTL/PreparedRead、2个durable。
- 新tests debug/release通过；完整all-features 62 tests + 2 doctests，3个subprocess入口按设计ignored。
  fmt、strict Clippy、精确源码CI及既有Round7控制CI通过。
- 最终normal/census ELF共84个完整状态smoke通过，实际编译输入前后相同。
- 实际ELF：Scalar/Inline退休allocation消失；Inline旧4,120B复制调用消失；
  Box退休stride40→16、Owned56→32，正常释放仍在解锁后。
  Owned函数反而增加379B代码，不把更小stride等同于通用速度改善。
- 普通native read/set严格指令结构仅冷panic位置指针不同，函数没有合并，也非byte-identical。
  这证明没有新增正常业务指令，不证明完整程序测时相等。

源码CI、定向语义、实际ELF、非作者harness/runner/byte合同审查均在 [audit](audit)。
审查者参与范围已披露；本项目内部交叉审查不冒充外部独立评审。

## 必须随补丁保留的合同

`shrink_to_fit`在当前shard写锁内可能分配和搬运，后续regrow再次付费；它不是跨shard
原子紧缩，也不删除尚resident的到期值。普通remove返回Value的拥有权；实验adapter立即
丢弃它才完成同步payload释放，不能篡改公共原生提取合同以追求更低删除时间。

Kevy byte强对照使用public set/get_with/del，相同byte输入、各自拥有化/复制/释放均计费、同借用24B读取消费，
阶段边界全量逐字节oracle。Kevy最后handle Drop异步释放空表，单列诊断；可比总额先逐key
同步删空。GlobalAlloc、mmap、内部used_memory和RSS/PSS分开记账，不伪造碎片率。
哈希算法不是同一控制变量：Nazo用std Hash/FxHasher，Kevy字节路径用KevyHash的双流
pipelined实现。冻结raw的统一hash标签保留并勘误，见
[HASH_CONTRACT_CORRECTION.md](audit/HASH_CONTRACT_CORRECTION.md)；完整产品差异不能归因于单个机制。
Nazo每次SET都构造新的Key/Value owner，Kevy命中未过期Key时可保留旧Key；同合同不等于同分配次数。

全部已归档完整进程使用既有共享实验锁；同机其他研究曾披露未锁的早期活动。性能数字属于共享guest
描述性观测，不能据合作锁宣布物理独占或确定因果。#35、PMU/NUMA、竞品durable全路径、
多核固定到达SLO及Redis/Valkey总体目标未由本轮关闭。

## 已完成路径给出的采用依据与代价

完整普通计时覆盖38配置各5次：原生非Clone容量峰→谷→维护→再增长、到期清理→重填→普通读，以及Kevy公共byte路径。所有逻辑阶段与定义内总额独立复算。维护的实物收益是表请求量减少；不能称为普遍提速。

| 条件 | 表请求B，维护前→后 | 维护wall最大ms | regrow CPU配对比 |
|---|---:|---:|---:|
| Native Inline4096 / 16 shards | 135,299,328→7,927,936 | 29.989 | 4.6895 |
| Native Box4096 / 16 shards | 1,343,744→78,976 | 3.665 | 2.1321 |
| bytes64 / 256 shards | 3,739,648→187,180 | 3.339 | 2.1015 |

上表每条件5轮，resident在维护前后不变；表量不包含owned payload。七个容量条件的表请求均减少93.75%–94.99%，但五个完整CPU配对中位比大于1，全部regrow中位比大于1。bytes64/256在shrink后再增长，普通read/mixed50 CPU五轮均较高，中位比1.558157/1.137568。普通源码未加分支不等于后续物理状态没有成本。

Inline4096 shrink/retain完整CPU配对中位比为0.963292，wall为1.029262。预声明去掉181/182整对后，四对CPU为0.855046，wall为0.887963，wall方向翻转；原第五对仍保留主表。不能采用更有利的四对数字来宣告稳定加速。

退休候选的局部删除没有通过默认采用门：Inline dense sweep CPU比0.0461，完整周期却为1.0977；Box dense完整周期1.1797。Owned dense/sparse较低的方向也保留，不以某一类收益抵消其他类型与普通路径反例。

Kevy同字节完整路径已保留全部控制。F7在这条确定性trace上已有的差异不算Q8补丁收益；双方哈希算法、内部表示与路由不同。全表、每轮范围及正反结果见[完整报告](REPORT.zh_CN.md)。

## 已完成审核与明确缺口

- 独立部分归档审核验证253份观测、506个gzip、3,177 logical checksum、2,671几何状态、759总额方程，以及807个精确直方图共49,445,286样本。
- 只聚合已完整190 throughput，生成512个汇总单元与384个配对单元；latency的25配置只有2/3轮、13配置只有1/3轮，没有补齐或跨轮凑对。
- 原342项完整gate明确拒绝；正式census没有执行，不能提供net allocator-live、累计申请、瞬间requested peak或碎片率。编译过计数ELF、小规模smoke不替代这些缺口。
- 第二次中断前253已完成；254未启动由controller先落盘running再Popen的顺序支持。当前物理尝试为253或254，唯一未知仍是第一次182。原342–343只是旧目标合同，不是实际已执行数量。

[部分归档审计](audit/PARTIAL_ARCHIVE_AUDIT.json) · [包级复核](audit/PACKAGE_AUDIT.json) · [完整门拒绝](audit/INCOMPLETE_FULL_GATE.json) · [中断审查](audit/SECOND_INTERRUPTION_REVIEW.md) · [容量采用审读](audit/CAPACITY_DECISION.md) · [保留证据](results/interrupted-c1)。

本轮按既定停止条款封存，停止安排新采集，没有启动恢复副本。原工具会话不可寻址不构成跨PID namespace无残留等待控制器的证明；冻结控制器获锁后先核对源码身份，在同一源码可见且无回滚等既定条件下，当前API-only身份会阻止它启动下一子进程。见[控制面可见性复核](audit/CONTROL_VISIBILITY_REVIEW.md)。F接收的是明确可选的容量能力及完整负结果，不是自动维护策略或已经通过所有预定性能门的替换。请按24行patch吸收并保留F自身当前修改，不以整份Store/DurableStore覆盖；未合入main。

