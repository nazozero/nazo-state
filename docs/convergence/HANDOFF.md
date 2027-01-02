> 历史说明：下列 acceptance/ 命令现在从 nazozero/benchmarks 的 nazo-state/ 目录执行。tools/acceptance/ 仍在数据库仓库。

# 历史版本验证记录

## 原生 Memory 与历史分片持久化（已移除）

历史源码版本为 `171f8b4d4e410f13515a8aae37c1a2f689689634`。普通 Memory 使用原生 `Store` 的分片锁。早期实验性的 `sharded-bytes` feature 及 `nazo-shard-journal` / `nazo-shard-persistence` crate 已随单 WAL 架构收口（Opt4C + Opt5R-V2 按需并行恢复）彻底移除，不再支持旧分片数据目录；历史记录见[本次整合决定](INTEGRATION.md#sharded-memory-and-byte-persistence)。

参见[冻结的六引擎实测与未决项](https://github.com/nazozero/nazo-state/blob/7c95e1dc26e11418ce96ece7479f8631940ad53b/research/shard-memory-adoption/REPORT.md)。

## 历史生产状态 · #100 已结案

运行时代码基线为 `23bcde6fb73f3acfd0e667ebffc4a55e4dbeefe5`，与冻结候选 `01927d9fb8b19c7429d279bd29315111f87b5611` 同树。随后主线交接提交的完整 SHA、两项主线 CI 和验证结果固定在 [#100 结案收据](https://github.com/nazozero/nazo-state/pull/100#issuecomment-7366904383)。

相关记录见[本次采用合同与证据链](INTEGRATION.md#100-adopted-on-main--explicit-byte-recovery)及[24013 十项裁决](https://github.com/nazozero/nazo-state/blob/11e05478588932c4735029b586e1bf24a6311a30/docs/audits/100-final-adoption/VERDICT.md)。该版本要求 64 位平台，嵌入式接口支持显式字节恢复。服务端配置已发生变化，当前选项见[服务端指南](../operations/server.md)。

本文件保留 `af3f425` 的原生基线记录。本次完整引擎与服务候选使用[整合决定及 U/V 验收合同](INTEGRATION.md)。

## 复现 #42 的构建

候选以 #42 最终检查点/PR 中的**不可变 commit SHA**为入口。
先 detached checkout 该 SHA，再运行 `python3 tools/source_manifest.py check`。
`source-manifest.json` 覆盖活动代码、工具、测试、文档和紧凑证据。
可执行文件按 Git 索引记录执行位，新增脚本或修改模式后先暂存再冻结。
`production-inputs.json` 单列相对 F9 八输入的精确差异。

这不是把 F9/F10/F11 历史 ELF 重新命名。新候选包含一个 open 冷路径正确性修复、
一个未使用依赖 feature 删除，以及新的验收构建上下文；必须重新构建和测量。
普通 Store/durable/commit 源码保持 F9，安全哈希和原生所有权不变。

已完成根库正确性门、真实目录同步正负控制、固定 RustSec 数据库的
版本范围检查和验收工具功能验证。**正式性能、跨竞品 ACK-crash 和 V 的
最终意见仍待独立执行。** 不能从这些状态推出全面胜出或数学最优。

## 1. 固定来源与环境

保留 checkout SHA、source-manifest 自身摘要、干净的 git status、编译器版本、
完整 Cargo.lock、构建命令、实际 ELF SHA、每个竞品源树和实际运行配置。
精确版本见 [versions.json](https://github.com/nazozero/nazo-state/blob/e4eec39fc7a26b50b28a7426cb71bdc536774bb4/acceptance/versions.json)。
原研究目录与旧采样包不参与新运行的 build 输入。

正式主机须提供核/SMT/NUMA、CPU 总预算、cgroup 可见祖先和配额、
内存、文件系统、设备及其他负载的收据。四个 worker 与一个公共 housekeeping
CPU 的示例必须按实际主机分配修改；同一 CPU allowlist 覆盖客户端和服务端总树。
不可见宿主或祖先继续写 unknown，不能以节流/steal 的零增量推断不存在干扰。

先校验最终源码与普通门：

```sh
python3 tools/source_manifest.py check
cargo +1.100.0 fmt --all -- --check
cargo +1.100.0 clippy --all-targets --all-features --locked -- -D warnings
cargo +1.100.0 test --no-default-features --locked
cargo +1.100.0 test --all-features --locked
cargo +1.100.0 test --all-features --release --locked
python3 tools/acceptance/check_directory_sync.py --output /absolute/new/directory-sync.json
```

所有输出使用新的目录。共同主机上按既有 `/tmp/nazo-state-round5-timing.lock`
协调完整子进程；不删除锁文件、不终止别人的测量。跨机器的独占需要宿主证据，
这把协作锁本身不是物理独占证明。

## 2. 只使用官方竞品，固定新构建

```sh
python3 acceptance/build_references.py --output /absolute/new/references
python3 acceptance/accept.py build --target-dir /absolute/new/acceptance-build
```

正式 Redis/Valkey 计划要求上述固定源码构建收据。版本 banner 相同的既有
二进制只能用于 smoke。Kevy 使用未修改的官方 7.0.0 crate 与锁定校验和。
禁止把高位路由、ExactVec、prepared-only 或仅 hash 的成绩写进默认读取列。

## 3. 先冻结有限计划，再执行

每个 panel 使用一个新目录和同一构建收据。以下为 core 示例：

```sh
python3 acceptance/accept.py plan --suite core --cpus 0,2,4,6,8 \
  --build /absolute/new/acceptance-build/acceptance-build.json \
  --reference-build /absolute/new/references/reference-build.json \
  --redis /absolute/new/references/redis-source/src/redis-server \
  --valkey /absolute/new/references/valkey-source/src/valkey-server \
  --output /absolute/new/campaign-core
python3 acceptance/accept.py run --plan /absolute/new/campaign-core/plan.json
python3 acceptance/verify.py --plan /absolute/new/campaign-core/plan.json \
  --output /absolute/new/campaign-core/audit.json
```

完整矩阵分为 core（640）、size（120）、tuning（80）、pipeline（120）、
durable（160）、open（150），另有 observer（4 进程/32 phase）。
每个正式 cell 默认五个独立重复，固定洗牌顺序，逐轮配对后再汇总。
构建和生成计划不会自动启动测量。

core/size/durable/open 是相应普通、对象大小、同步持久化、计划响应合同；
tuning/pipeline 为必须保留的强对照，不能用它们覆盖默认配置。
observer 检查计时干预，不能产生可移植的“读钟常数”。若只需要特定部署的验收，
可事前明确子集，但不能随后宣称通过被省略的完整目标。

保存每个已启动 ID 的 attempt、源/ELF、命令、环境、stdout/stderr、
HDR、oracle 和完成/排空/CPU/内存收据。失败或缺失不能改名重跑覆盖；
修正工具后必须建立新身份，保留原失败。不能延长曝光直到排名满意。
正式低样本项保留 insufficient，不借总体或其他 pass 的样本。

## 4. 性能判定口径

[criteria.json](https://github.com/nazozero/nazo-state/blob/e4eec39fc7a26b50b28a7426cb71bdc536774bb4/acceptance/criteria.json) 是事前工程门槛，不是已测结果：

- 错误、oracle 错误、丢失/重复请求必须为零。
- P99.9 至少 100,000 个本角色/本窗口样本；不等于独立同分布或 SLO 证明。
- “无回退”审查对事先声明的同合同参照使用吞吐 0.95、CPU/RSS/PSS 1.05、
  角色尾部 1.10 的中位比警戒线，且逐条检查不利重复。
- “显著胜出”需同合同、同 observer cell 的吞吐至少 1.10、
  CPU/内存/尾部至多 0.90，并至少 4/5 重复有利。
  这是明确的工程定义；不能给单次差异套统计显著性的名称。
- 全面胜出必须满足全部必需可比较 cell 和角色；缺项、unsupported、
  不合格 CPU 窗口或反例不得用加权平均消除。没有尾样本的 throughput pass
  只评价自身吞吐/CPU/内存；独立 latency pass 另作判断，不拼接成同一运行。

区分四层：无逐请求计时容量、计划到达响应、真实客户端端到端、API/引擎内部。
当前 open 是 worker 自己 pacing，无真实 producer enqueue；它的结果只能标
scheduled response。API wall 包含适配器、校验、分配/Drop 和停跑。
需要真实端到端服务 SLO 时，必须另定义实际 emitter/admission/completion 接口；
不得把当前隐式 FIFO 当成已测排队系统。

15k/s、60k/s 是固定历史锚点，不是容量或应用 SLO。CPU/PMU/sched/clock
诊断的可见性必须逐项报告；FIFO 只描述传播。所选 21.363ms 首发片段位于
API 前，不支持修改引擎 hash/锁。完整首发机制须有同 clock、OS TID、
绝对 epoch 和足够前序事件；缺失时停在 unknown。

## 5. 持久化验收单独通过

现有 durable 面板只对齐成功单键同步写：Nazo Sync、Kevy Always、
Redis/Valkey AOF always；维护策略显式相同，保留实际配置回读。
clean reopen 不是 crash certification。

独立 ACK-crash 入口已落为可执行工具，预先固定四引擎 × ACK 17/257/4097
以下 12 项需要在目标文件系统上独立验证。

```sh
python3 acceptance/crash.py \
  --build /absolute/new/acceptance-build/acceptance-build.json \
  --binary /absolute/new/acceptance-build/release/acceptance-crash \
  --reference-build /absolute/new/references/reference-build.json \
  --redis /absolute/new/references/redis-source/src/redis-server \
  --valkey /absolute/new/references/valkey-source/src/valkey-server \
  --data-root /absolute/qualified-storage/crash-data \
  --out /absolute/new/crash-acceptance
```

控制器保留外部 ACK ledger，使用可区分的 key/version，在事前固定的 ACK 数
执行 SIGKILL，持续收齐所有可读的完整 ACK 行，再重开逐键验证全部 ACK。
串行 writer 最多有一个尚未确认的写，因此恢复版本不得高于最终全局 ACK_count+1；
该未确认操作可以完整存在或不存在，任意未来版本不能混作合法结果。
功能用的 `--smoke` 只检查一个 Nazo ACK17 case，不完成跨引擎验收。
跨键事务还须检查不可出现单边恢复。每个竞品的 EIO、发布前同步、
跨 shard 原子性和 TTL 精度须分别审查，不以成功吞吐反推等价。
物理掉电另需专用设备/文件系统验证，当前仍未认证。

## 6. V 的最终问题清单

V 从不可变源码重看 borrow/ownership、Hash/Eq、FnOnce、panic/Drop 边界、
锁顺序/事务发布、bucket 失效、TTL summary、WAL/frame/commit ticket、
poison/unwind、目录同步、checkpoint 和恢复；特别复核新增目录失败重试修复。

复算每个正式 plan 的完整收据、CPU 分母、角色 HDR、有效配置与源身份，
核对缺失/不利轮次是否完整保留。再按固定数据库和应用最终 feature graph
复核依赖公告；本 crate 的默认 feature 删除不阻止下游应用重新引入其他依赖。
当时的 RustSec 检查未覆盖未知漏洞、yank、OS/C/compiler/std 或利用链。

最终意见明确区分：

1. 生产实现是否达到正确性与安全发布条件；
2. 每个比较合同的性能是否合格及有哪些反例；
3. 是否具备全面性能胜出的证据；
4. 哪些环境/故障保证仍未被验证。

保持 #42 开放直到这些外部验收完成。没有新证实的引擎成本，就不启动新算法候选。

## 分片日志与全库恢复点

实验源码、采用范围、三机对照、故障反例见[组合实验记录](https://github.com/nazozero/nazo-state/blob/c74fcfe28c3c84032e2f72c8090cd001834d8146/research/global-cut/HANDOFF.md) 与 [结果](https://github.com/nazozero/nazo-state/blob/c74fcfe28c3c84032e2f72c8090cd001834d8146/research/global-cut/README.md)。
