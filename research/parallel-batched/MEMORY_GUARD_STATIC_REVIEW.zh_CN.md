# Ordinary Store 守卫脚本：静态审阅

日期：2026-12-01。被审阅文件：`research/parallel-batched/memory_guard.py`，SHA-256 `76f33173181452e38c11f4a69e842d0febab2d53e0e4099a08c2a26ef07eb069`。以下行号和发现绑定这份脚本；后续修改须另行核对。**本审阅没有编译、导入执行该脚本或运行测量，没有取得 timing flock。**

## 已确认的实验范围

主路线满足“用原 F ordinary Store 客户端守卫内存路径”的目标：

- 构建命令明确 `--bin acceptance-closed`，path 为原 `acceptance/Cargo.toml`；没有把 durable 研究 harness 换成新的内存微基准。
- 运行明确 `--engine nazo --mode memory`。原 `acceptance/closed/main.rs:498–503` 进入 `engines::Nazo::new`，实际使用普通 `nazo_state::Store`。虽然同一个 acceptance ELF 编译了 persistence 功能，运行路径没有调用 `DurableStore` 或并行构造器。
- 五格为 `read/1/64`、`read/4/64`、`changing_write/4/4096`、`mixed20/4/64`、`tx2/4/64`。独立 throughput/latency，各三轮、每轮 base/S3 相邻配对，共 **60 个独立进程**。每对持有共享 timing flock，执行顺序跨轮反转。
- build receipt 记录全部 `src/*.rs`、acceptance closed 的六个 Rust 文件及相关 manifests/lockfiles。执行前要求 `src/store.rs` 和 acceptance 文件对应指纹一致。静态 `git diff af3f425 -- src/store.rs acceptance/Cargo.toml acceptance/Cargo.lock acceptance/closed` 无差异。
- 原 `acceptance/verify.py::check_output` 核对完整值/最终状态 oracle、操作数和角色数、HDR 桶与分位数、CPU 窗口及 RSS/PSS。P99.9 的 100,000 样本门槛保留在每份独立输出中。

## 测量前应修正的三个确定性边界

| 位置 | 可构造的问题 | 最小修正 |
|---|---|---|
| 第 37、44 行及 build receipt | `rustc +1.100.0 -Vv` 检查的是该代理；随后 Cargo 可受继承的 `RUSTC` 环境覆盖，实际编译器与已记录身份不同。receipt 未记录 `RUSTC`。 | 解析 1.100.0 sysroot，给 Cargo 显式传入该 `bin/rustc`；验证并记录实际 `-Vv`；固定/记录 wrapper。`parallel-cold/build.py` 已准备同类修正，未执行。 |
| 第 78、132 行 | `--cpus 0,0,0,0` 的列表长度为 4，通过当前检查；内核 affinity 实际只有一个 CPU，但 verifier 用 `len(cpus)=4` 验 CPU 上限。 | 要求 `len(set(cpus)) == len(cpus)`，并保留允许集合检查。 |
| 第 92、136 行 | 第一进程失败时还没有 `rows.jsonl`，但已经写下失败回执；再次使用相同目录会通过“无 prior attempt”检查并覆盖首次失败证据。 | 在运行前持锁，用独占创建的 attempt marker 声明该输出目录已尝试；拒绝已有运行回执。不要仅以首条成功 row 作为开始标记。 |

这三项属于脚本的身份/验算/记录完整性边界，并不说明 ordinary Store 本身存在性能回归。它们均可在不改 F Rust 客户端和生产代码的情况下修正。

## 汇总与来源的补充建议

`pairs.json` 第 157–160 行会先过滤空指标，然后将剩余比值写成无轮号的 `per_rep` 数组。若仅两轮达到某角色 P99.9 门槛，将无法从该数组本身知道缺的是哪轮，且其中位数并不代表三轮均合格。保留 `[{rep, ratio}]`、`missing_reps` 与有效轮数；不要为少数有效轮补齐尾延迟资格。原始逐进程输出应继续完整保留。

两份 build receipt 宜同时检查实际 compiler 完整身份和有效 `RUSTFLAGS`、`CARGO_ENCODED_RUSTFLAGS`、profile opt/LTO/codegen-unit 等条件一致。只匹配源码不足以排除不同编译配置；这是可在启动前验证的比较条件。`source_files` 对 core/client 的比较宜比较两个筛选后字典的完整键集合及值，避免只遍历 baseline 而漏掉 candidate 新增客户端输入。

plan 目前固定 build receipt 的路径，而非 receipt 内容哈希；`run.py`/本目录 `verify.py` 提供的辅助函数也未进入 plan 的 source identity。若要将计划作为完整归档入口，宜固定 receipt SHA-256 和全部实际使用的 Python 文件身份，且在开始/结束核对。现有 ELF SHA 检查仍然有价值，不应被路径身份替代。

## 结果解释必须保留的边界

此守卫使用原 F 的时长型循环：throughput pass 不做逐请求延迟计时，但每 64 次循环检查时间。它不是本轮 durable quota/common-stop harness 的“无逐操作时钟”路径；跨这两个 harness 的绝对速率不能直接合并。

`tx2` 沿用 F 的标量双键 `+1/-1`，见 `acceptance/closed/engines.rs:92–108`。该格的 `payload=64` 是统一配置字段，不代表事务写两个 64 B 字节值。其目的为 ordinary 多键锁/事务路径守卫。

RSS/PSS 是该 acceptance 进程的采样值，包含数据集、线程和该客户端自身的直方图/运行时对象；不声称为 Store 独占内存。CPU allowlist 不是逐 worker 固定，也不证明物理核心独占。默认 1 s × 3 轮适合本轮守卫筛查；保留每轮与每角色结果，不能据此自动发出全部负载的性能验收。
