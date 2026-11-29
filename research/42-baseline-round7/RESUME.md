# Issue #42 第七轮恢复入口

先读 [完整报告](REPORT.zh_CN.md) 和 [工程决策](DECISIONS.md)。本轮已经完成，不是待执行任务列表。**不要因恢复而重跑第六轮、450 个完整路径进程或 108 个外部诊断进程。** 没有本轮仍在运行或排队中的硬件实验。本次刷新也已确认 P 的 390 个进程、Q 的 403 timing + 31 census 全部完成；未来有新提交时读取它们新的固定状态，不自行重跑这些矩阵。

## 当前状态

- 工作分支：`research/42-baseline-round7`；[Draft PR #46](https://github.com/nazozero/nazo-state/pull/46)。main 没有合并，固定为 `306d40af3cbf2fa591ddc7735064078ce2000903`。
- 最终目标仍是等价语义、正确性及持久化保证下，吞吐、CPU、内存、P95/P99/P99.9 共同显著超越 Kevy Embedded、Redis、Valkey；本轮尚未达到。
- 固定测量实现包含事务 bucket-position 复用与已有过期下界的无读锁观察。没有新增 TTL 树、位置层、参与者协议、运行时模式或记录字段。
- 测量证据先发布于 `57f07a0233ef3ec043e037e61b1ef75a1b6c2e6b`，随后源码再吸收 P 最终两个条件插入方法的锁外同步 rejected Drop。四个定向测试 debug/release、fmt、严格 Clippy 已通过；新源码没有被追认成旧 450/108 的测量来源。见 [POST_MEASUREMENT.md](POST_MEASUREMENT.md)。
- 组合候选不晋级默认。维护局部收益成立，普通原生读、四线程字节读/混合负载、部分尾部和生命周期反向结果也成立。不能互相抵销。

## 固定来源

| 用途 | 来源 |
|---|---|
| 原 Baseline | `306d40af3cbf2fa591ddc7735064078ce2000903` |
| 第六轮完整研究 | `564a15be867ba8c7c8d2f621bf1d637641317dce`，PR #43，1,687 观测已完成 |
| 本轮测量时生产源码 | `b1a529b0fc13b23823af0c8e9f7706a549172fe3` |
| 当前测量后源码 | [POST_MEASUREMENT.md](POST_MEASUREMENT.md) 及其 source-bound validation，P 最终 8+/4− 跟进 |
| Same-ELF 测量源码 | `0c3f24eae79a6b86b495834d4e7562ad46414f57` |
| 外部 wrapper 冻结及启动 HEAD | `2a89e185e5b1f630621e81775e3ee1d3c162e8b6`；mainbench 的 20 编译源逐字节匹配 `b1a529b` |
| P/Q 最新刷新 | [PQ_REFRESH.md](audit/PQ_REFRESH.md)，包含第六轮最终及第七轮最新固定成果、计划/完成区分 |

不得把 artifact publication commit 或运行时查询的 `source_revision` 当作实际编译来源。真正的输入绑定是 build receipt 的 before/after 源摘要与实际 ELF 摘要。`source_dirty` 包括未提交研究文件，不代表允许修改已声明的编译输入。

## 已完成观测与恢复校验

| 证据 | 数量 | 路径 |
|---|---:|---|
| Native / bytes / lifecycle | 252 / 180 / 18，共 450 | `results/complete-paths/` |
| Memory / pipeline32 / configured sync ack | 72 / 12 / 24，共 108 | `results/deployment/` |

每项配置恰好三轮。每个目录保留 `manifest.json`、`receipt.json`、`summary.csv` 与无损 `runs.jsonl.gz`；完整路径另有 build receipt/log，外部 build receipt/log 在 `audit/DEPLOYMENT_BUILD.*`。只要核验来源与数字，不需要启动引擎或重新编译。

```sh
python3 - <<'PY'
import gzip, hashlib, json
from pathlib import Path
base = Path('research/42-baseline-round7/results')
for name in ('complete-paths', 'deployment'):
    directory = base / name
    raw = gzip.decompress((directory / 'runs.jsonl.gz').read_bytes())
    receipt = json.loads((directory / 'receipt.json').read_text())
    assert hashlib.sha256(raw).hexdigest() == receipt['runs_sha256']
    assert len(raw.splitlines()) == receipt['completed_rows'] == receipt['expected_rows']
    assert hashlib.sha256((directory / 'summary.csv').read_bytes()).hexdigest() == receipt['summary_sha256']
    print(name, receipt['completed_rows'], 'retained observations verified')
PY
```

若某审查脚本需要原文件名，可从 archive 恢复 `runs.jsonl`；该解压副本不进入 Git。CSV 使用原始 CRLF，不能为了 whitespace 检查改写它再继续沿用原摘要。完整性清单见 [FINAL_INTEGRITY.json](audit/FINAL_INTEGRITY.json)；它不哈希自身，避免循环身份。

## 不能丢失的结果

默认 256 shards、65,536 原生键下，Baseline → candidate：

- 无到期全 sweep：5,244.054 → 230.599 ns；完整稀疏周期：6,162.175 → 1,626.675 ns。
- 普通 read：34.987 → 38.982 ns，process CPU：34.991 → 38.987 ns/op。
- Churn P99.9：480 → 586 ns；tx2 P99.9：517 → 564 ns。
- 16-shard 稀疏周期：20,138.093 → 19,820.069 ns，没有实质收益；到期分片仍扫描。
- 四线程 bytes read：16.427 → 14.059 Mops/s，Kevy 18.682；mixed50：7.702 → 6.285，Kevy 7.266。
- 42 个进程 VmHWM 端点下降，原因未调查，不能当作精确单调峰值。所有读数原样保留。
- 候选 miss 的不利运行 193.708 ns/op wall、193.815 ns/op CPU 未删除；另外两轮约 22–23 ns/op。

外部诊断再次出现四线程 read / mixed50 低于 Kevy；即使一些写入指标更好，也不改变不晋级结论。其 oracle 只有 inherited checksum 消费与无操作错误，并非完整 exact-state。所有 24 个 durable 运行样本不足以报告 P99.9；没有跨引擎断电、持久事务或每次同步系统调用验证。pipeline 尾部始终是 32 请求整批，不能除以 32。

## 已有审核与硬件边界

Rust 精确 1.100.0，Edition 2024。格式、严格 Clippy、语义/并发/持久恢复测试与三个 GitHub 工作流已通过；详细 CI 链接在报告中。源、分配/Drop 合同、实际 sweep ELF、完整路径算术、外部算术和最新 P/Q 均有分开的审查，避免把一种证据冒充另一种。

当前共享 guest 只有 affinity 0–8，物理独占、NUMA 和 PMU 门 #35 未通过。没有 fixed-arrival SLO。进程 RSS/PSS 包含 harness、allocator 和线程状态；Kevy post-drop 可能重叠异步 teardown。原始逐操作 latency vectors 未保留，不能从聚合重建分位排名。

## 后续只收敛具体成本

1. 先读取本轮普通读实际 ELF 调查及 P/Q 最新固定报告，保留未知因果边界。
2. P 最新最终提交 `8250e7456092ccb880f4ef38478255d44b47d9f5` 已完成 390 个进程，明确否决 guard 数组默认采用；不得因 census 少一次分配继续集成。只整合其最终 `adoption/rejected-candidate-drop.patch` 的两个条件插入方法，并审查同步 Drop、失败与 durable 健康检查窗口；新源码单独命名，不沿用旧 450/108 行的性能身份。
3. Q 最新最终提交 `934fb464bcb800d6c4445d6ec83d191ff4fdcc5e` 已完成 403 timing + 31 census，否决六谓词 full-hash prefilter 默认采用。保留已有 cached hash、inline Swiss/native 所有权及 absent-only 惰性插入，不新建运行模式，不重跑其矩阵。
4. 只有能指出可删除的分支、重复查找、容器分配或额外临界区工作，才实现下一个最小 patch。不得用新结构补偿一个未解释的回退，也不为算法原创性或理论统一增加成本。

准入仍是完整路径、真实硬件与公平强对照，不是单项最佳数值。没有 main 合并授权。
