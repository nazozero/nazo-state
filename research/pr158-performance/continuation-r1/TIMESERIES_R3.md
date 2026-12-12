# PR #158：R3 原生 TimeSeries 单 reactor 公平性实验归档

## 结论与使用边界

这组实验支持一个范围明确的结论：在旧版源码、每个服务各占一个逻辑 CPU、
KV 单 FIFO 连接以每秒 2,000 次固定到达、同时通过真实协调节点执行远端
TS.MRANGE 的合同下，原生分片查询大幅降低了 KV 的排队及端到端尾延迟，也
降低了两个服务的累计 CPU 时间。但 **service-only P99 多数变差，普通 A 组
方向不稳定**。这些负结果与改善结果同时保留，本包不据此宣布全局性能回退
已经消除、方案已达到帕累托最优，或 PR #158 已完成。[根复核记录](measured/root-audit.json)

**1,620,000 次是预先固定的到达总量，不是最大吞吐实验。** 27 个窗口各安排
60,000 次请求，每个窗口 30 秒，80% GET、20% SET。所有请求最终均通过
oracle；其中 1,619,992 次在各自的 30 秒内完成，另外 8 次在有界 drain 中
完成。最长 KV 工作结束时间为 30.002524 秒，未用延长窗口提高吞吐数字。
这说明该固定负载下的完成情况，不能据此宣称系统最大吞吐为 2,000/s，或
原生方案的峰值吞吐提高了多少。[执行回执](measured/execution.json) ·
[27 窗口聚合](aggregates/cells.json)

## 实际源码、二进制与实验合同

| 身份 | 实际 commit | 实际 tree |
| --- | --- | --- |
| p0、p1 共同父版 | `a8d805bbbefb64f2ea505d516b793ec27530c972` | `f11c468f04edb6e23e6e7f0fef5f3949a4bb9884` |
| c0 原生候选 | `27a7c8095e23afb18d01602b10d4157ffda91508` | `f9effa4e26807f619ad2f6448e315053c9d610b2` |

a8d 的父提交是 e08，27a7 的父提交是 a8d。这是 **e08 谱系**的真实实验，
不包含随后 a097 的路由 fence、320c 的 FULLRESYNC admission、bbf 的
UNPAUSE 修复及当前 7f 集成结果。它不能替代 bbf/7f 对照，更不能替代默认
多 reactor 验证。[实际 Git 谱系](artifacts/source-lineage.txt)

两臂均为正常完整功能构建：O3、CGU 1、ThinLTO、debug 1，不使用测试 ELF、
特化 CPU、关闭 Lua 或削减功能。正常构建 helper 为
`0a582217155eb696d943ace41c48bd261ad92996`，CI run 为
[48913788396](https://github.com/nazozero/nazo-state/actions/runs/48913788396)。
原独立审核将实际 rustc 命令、Cargo 原始输出、完整 feature/dependency
合同、源码 tree、实际 ELF 哈希和构建阶段退出状态互相核对；可见归档中
两个 arm 的 `normal.stderr`、`normal.jsonl`、`normal-rustc-contract.json`
和 manifests。[正常构建审核](frozen/timeseries-fairness-source/normal-artifact-root-audit.json)

| 身份 | 正常 server SHA256 | 原始字节数 | immutable artifact ID |
| --- | --- | ---: | ---: |
| parent | `f3b312810a85087ba4247481dc8ef15a9becf614695c640e746d55e63eee07e6` | 355,530,952 | 16590704457 |
| native | `48c8e7ef52d7392fb8889a22f6ad943a7e21c9e6974a518a02a2a5b698b8bec7` | 355,849,112 | 16591480132 |

每个窗口重启两台自有进程，p0 与 p1 复用同一 parent ELF 路径及 inode。
peer 固定 CPU 0、coordinator 固定 CPU 1、KV 与控制各自的独立进程固定 CPU 2、
TS 客户端及调度进程固定 CPU 3。实际线程 affinity、CPU tick、RSS/PSS、
退出和回收均保留。每个条件的三块执行次序依次为 p0/c0/p1、p1/p0/c0、
c0/p1/p0，不能只挑选对候选有利的父版重复值。[进程与回收摘要](aggregates/ownership.json)

完整功能保持编译。每轮均先建立并验证相同的 128 条远端序列、每条 128 个
样本、COUNT 128、相同标签、DB 0、AUTH、明确拓扑及 600,000 ms TTL。各条件
都有相同的分布式预检，因此 A 是经过 TimeSeries 预热后的普通流量，不是
“从未使用模块”的冷启动或空闲内存实验。期望响应保留 RESP 类型、标签、
样本顺序和值，仅归一化外层分片返回顺序。[冻结 runner](frozen/timeseries-fairness-source/fairness.py)

## 三种延迟不能混用

客户端保留每次请求的预定到达、开始发送、发送完成和回复完成时间：

- queue：预定到达至开始发送。
- service：开始发送至回复完成。
- end-to-end：预定到达至回复完成。

原客户端只有一条 FIFO 连接。在途请求阻塞时，后续已到达请求尚未发出，
其等待计入 queue。一次较长的在途停顿可能使许多后续请求排队，所以
end-to-end P99 和 service P99 可能呈现相反方向。此解释说明两个指标为什么
必须分别保留；本包没有用它宣称负结果的全部微观原因已经查清。
service 定义没有改为 write 完成之后计时，也没有删掉慢请求。
[冻结客户端](frozen/timeseries-fairness-source/client.rs)

## B：公平性收益很大，service P99 负结果明确

B 在固定 KV 到达之外，通过真实 coordinator 安排 120 个 TS.MRANGE 槽位，
每秒 4 个、最多一个在途。被前一查询占用的槽位保留为 `missed_busy`，不
补发突发请求，也不通过闭环降低 offered work。

| 窗口 | KV end-to-end P99，ms | KV service P99，ms | 两服务 CPU，s/30s | TS 完成/错过 |
| --- | ---: | ---: | ---: | ---: |
| B-0-p0 | 102.594 | 0.147 | 11.33 | 115 / 5 |
| B-0-c0 | 6.598 | 0.534 | 2.34 | 119 / 1 |
| B-0-p1 | 231.239 | 0.265 | 12.63 | 112 / 8 |
| B-1-p0 | 241.213 | 0.170 | 12.56 | 110 / 10 |
| B-1-c0 | 2.698 | 0.186 | 2.22 | 119 / 1 |
| B-1-p1 | 125.412 | 0.204 | 12.19 | 110 / 10 |
| B-2-p0 | 195.174 | 0.170 | 12.06 | 114 / 6 |
| B-2-c0 | 3.497 | 0.245 | 2.48 | 118 / 2 |
| B-2-p1 | 233.032 | 0.204 | 12.73 | 113 / 7 |

上表原值来自[根复核逐窗口结果](measured/root-audit.json)，完整纳秒值在
[cells.csv](aggregates/cells.csv)。下列百分比是**每块分别相除之后，取三块
变化百分比的中位数**，不是把多个窗口的 P99 混合成一个 P99：

| B 指标 | c0 相对 p0 | c0 相对 p1 |
| --- | ---: | ---: |
| end-to-end P99 | −98.21% | −97.85% |
| service P99 | **+43.72%** | **+20.04%** |
| 两服务累计 CPU | −79.44% | −81.47% |
| 两服务采样峰值 PSS | −18.80% | −23.00% |
| 两服务采样峰值 RSS | −18.90% | −20.98% |

六次 c0/parent 成对比较中，五次 service P99 变差。B-0 相对 p0 的 service
P99 增幅为 263.02%；B-1 相对 p1 则改善 8.91%，这一例也保留。端到端逐块
降幅相对 p0 为 93.57%–98.88%，相对 p1 为 97.15%–98.50%，不将全部窗口
笼统写成同一个“98%”。CPU 是两个进程累计执行时间，不是峰值吞吐或一个
被外推的总利用率。[全部成对变化](aggregates/paired-comparisons.json)

原生臂实际完成的 TS 查询更多，错过槽位更少，同时消耗更少服务 CPU。这是
此固定负载合同内的正面证据；TS 最多 120 个槽位，没有给 TS 标 P99，也没有
把其完成速率当作 TS 最大吞吐。

## A：普通路径未证明稳定改善

| 块 | p0 end-to-end P99，ms | c0 end-to-end P99，ms | p1 end-to-end P99，ms |
| --- | ---: | ---: | ---: |
| 0 | 6.689 | 2.475 | 9.491 |
| 1 | 4.033 | 5.652 | 4.462 |
| 2 | 2.721 | 6.245 | 3.675 |

A 第一块改善，后两块变差。成对变化中位数为 c0/p0 **+40.14%**、c0/p1
**+26.68%**。service P99 的对应中位变化为 −5.75% 和 +6.63%，方向亦不统一。
不能因 B 的显著收益而宣称普通 KV 无回退。[A 原始聚合与比较](measured/root-audit.json)

同一 parent 的 A/A 重复本身也有波动：A 的 p1/p0 end-to-end P99 在三块中
分别增加 41.89%、10.63%、35.06%；B 的 p1/p0 更分别变化 +125.39%、−48.01%、
+19.40%。这要求保留父版重复、顺序与每块原值，不能用单次最好结果作验收。
采样 PSS/RSS 在这个预热合同内较低，也不能据此证明所有未使用能力的冷态
开销已消除。

## C：控制与暂停语义通过，不能冒充 B 的普通公平性

C 在 B 之上主动运行暂停和 deadline 控制。每个 C 窗口中，PING、CLIENT ID、
BLPOP 20 ms **各有 1,000 个样本**，共 3,000 个控制回复。每类刚达到预声明
的 P99 最低门槛；它不是 3,000 个某一类命令，也不能据此宣称尾部估计在
不同负载下均稳定。九个窗口都保留了三类的 service 与 end-to-end 数据。
[逐类控制数据](aggregates/cells.json)

每个窗口另有 **32 次** PAUSE WRITE → 在途 INCR → 旧值不可变 → UNPAUSE →
单次 ACK 与新值可见的独立检查。九个窗口全部完成；共 288 次暂停检查。
32 次暂停只报告原始时间和最大值，**不报告 PAUSE P99**。TS 的 120 槽位也
不报告 P99。控制 BLPOP 要求不少于 19 ms，使用 1 ms 的时钟容差核验其
20 ms deadline；没有缩短超时语义。

原生三块暂停最大总时长为 30.618、13.650、13.048 ms；父版六个值为
82.928–234.053 ms。这仍是主动暂停条件下的观察，不能用作无暂停 B 的
延迟替代。C 也不是每个 service 指标都改善：例如 C-0 的 PING service
P99，c0 为 2.553 ms、p1 为 2.155 ms；同块 CLIENT ID 分别为 0.547 ms 和
0.328 ms。负结果没有从表中删除。

## 前置失败与工作集调整没有丢失

最初计划使用 512 条序列 × 128 样本。前两次预检先暴露作者 oracle 错误：
RESP2 TS 数值应为 `+` simple string，作者曾错误预期 `$` bulk string。
修正采用既有 `timeseries::numeric` 与原 probe 的精确格式，没有增加类型
归一化。r1/r2 的错误源快照、异常及退出回执均保留。[预检索引](preflight/index.json)

修正后，parent 在默认配置下的真实分布式回复为：

```text
-Multi-keys command failed. ERR not enough memory script: f0a189704e9c47856dd96ffd1da3b57dcfd92d3b, on @user_script:1.
```

[精确失败回复](preflight/ts-fairness-preflight-r4/results/parent/failed-distributed-preflight-actual.json)
与退出 1、quiescent 回执都保留。native 在同一 512 × 128 默认配置下完成
精确回复、全部 512 源 DUMP 对照和 64 KV 检查。随后双方均在相同默认配置的
128 × 128 工作集上通过，才开始 27 个测量窗口。未修改 Lua 默认 VM 预算或
关闭 Lua，也没有将 parent 的 OOM 当作成功吞吐记录。
[512 native 预检](preflight/ts-fairness-preflight-r5-native/results/execution.json) ·
[128 双方预检](preflight/ts-fairness-preflight-r6-common128/results/execution.json)

r4 缺少单独命名的源快照文件，但其执行回执记录的源 SHA 与 r5-native 保存
的完整源文件逐字节相同；归档索引明确复用该相同快照，没有重新猜造失败
当时的源。r6 的源 SHA 与最终冻结的 128-series runner 相同。

## 证据完整性、空间回收与复现

root 已独立重放全部 1.62M 行：检查固定到达、每键序列、回复标记、三种延迟、
TS 槽位、控制/暂停、CPU tick、PSS/RSS、线程 affinity、时钟与回收。54 台服务
均按预期 SIGTERM 回收，工作进程退出正常，外层 owned group 不再存在。
记录的墙钟与单调钟偏移漂移为 −762 至 +10 ns。此次打包只复制既有根复核，
未把另一轮没有执行过的 raw replay 写成已通过。[完整根复核](measured/root-audit.json)

原始 450 个 cell 文件共 **260,515,518 字节**，不在本包重复复制。
[完整 SHA256 清单](measured/raw-inventory.json)覆盖它们；另有全部 86 个前置
预检文件的[哈希清单](preflight/raw-inventory.json)。顶层执行回执、环境、索引、
源、正常 producer 原始输出和小型失败文件已复制。哈希清单不能恢复丢失的
原始字节，不能把这个小包说成已经包含全部 raw。
[原始数据位置与范围](raw-location.json)

空间紧张后，root 删除了两个已完整审核、可按 immutable artifact ID 重取的
旧 server body，及 parent 的同 inode 副本；回收 711,393,280 字节。**本包
不声称旧 server body 仍驻留**。其当时的 ELF 哈希和审核证据仍有效，但未来
重新执行服务须先恢复真实 artifact，并重新核对 body 的 hash/size。
[空间回收回执](artifacts/artifact-space-recovery-r3.json)

证据还有一个明确边界：`kv-final.txt` 是客户端记录的期望最终状态，实际最终
GET 校验由冻结客户端的 `final_valid` 与成功退出证明；DUMP/TTL 后置对照同样
由冻结 runner 与退出状态证明。它们不是另存的一份完整最终回复 transcript。
也没有声称对 artifact 未归档的全部 transitive rlib body 做过独立重哈希。

在原始 raw 尚在时，可用下列只读复核命令。可移植 replay 仅改输入/输出路径，
保留原根复核的所有数据断言，并要求重新生成的两个 JSON 与本包记录完全
相等；输出必须是新目录，不能覆盖旧证据。此次已做 AST 和差异检查，未
重复执行这轮完整 replay。

```sh
python3 replay.py \
  --raw-root /workspace/scratch/9b095fa4a08b/ts-fairness-measured-r2 \
  --output /absolute/new-ts-r3-readonly-replay
```

原性能命令及完整参数保存在 `measured/execution.json`。恢复相同真实 artifact、
核对相同默认构建合同、编译同一冻结 Rust 客户端后，核心命令是：

```sh
python3 frozen/timeseries-fairness-source/fairness.py \
  --binding /absolute/restored-r3-binding.json \
  --builder-helper frozen/timeseries-fairness-source/builder-helper \
  --client /absolute/restored-or-rebuilt-client --client-sha256 ACTUAL_CLIENT_SHA256 \
  --cpus 0,1,2,3 --output /absolute/new-r3-fairness-output
```

应通过原 `owned.py` 外层进程组 supervisor 执行，并保留新的源、ELF、命令、
退出与回收回执；`frozen/run_ts_owned.py` 保留实际原包装器。若只调整路径，
也要保留路径差异和新 source hashes。新测量不会变成原 27 窗口的历史证据。

后续验收仍需要最新集成源码的正常 ELF、默认多 reactor、三 lane 并发合同，
并继续观察 service P99 与普通路径。当前 R4 源准备不在本包冒充已测结果。
