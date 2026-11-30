# Tail-only v2：共同停止的长尾测量

**执行状态：预注册的 24/24 过程已全部完成，返回码均为 0。** 最终数字与每角色
资格见 [TAIL_RESULTS.zh_CN.md](TAIL_RESULTS.zh_CN.md)，独立原件复核见
[TAIL_INDEPENDENT_AUDIT.zh_CN.md](TAIL_INDEPENDENT_AUDIT.zh_CN.md)。下文保留
注册时的方法与身份，不反向改写测量计划。

v2 功能门已经通过，24 个正式长尾进程已单独注册；注册时未执行任何长尾测量。S1 生产源码没有改变。新版本只改测量 harness/controller：让已经达到最低样本工作的调用者继续真实请求，直到所有调用者均达标，随后共同停止并收齐在途请求。[验证收据](evidence/tail-v2-validation.json)、[独立静态审查](TAIL_V2_AUDIT.md)、[新计划](evidence/qualified-tail-steady-v2/tail-plan.json)

## 为什么单独建立 v2

原 fixed-work v1 每 worker 执行固定 N 次后退出。其四调用者基线 36/36 进程在第一个 worker 结束之后仍有超过 10% 的测量时长，中位 34.773%，最大 50.439%。这是固定批任务的真实完成形态，但不足以将整个长尾人群称为四调用者持续闭环负载。原 v1 长尾计划因此在执行前停止，数据未重标、未删除；新的 v2 有独立源身份、构建、计划和输出目录。[完整结果复核](REVIEW_RESULTS.md)、[原计划未执行说明](evidence/qualified-tail-1rep/STATUS.md)

v1 精确 main/Cargo/lock 与两份既有 build receipt 逐一匹配。实际执行 controller、后来注册但未执行的 tail controller、生成器和旧审计源码均保存于 [v1 快照 manifest](evidence/harness-fixed-v1/manifest.json)。这些源码应恢复到原 `research/persistence-sync-concurrency/bench` 相对位置再构建；快照内的 path dependency 保留原样，不应直接在快照目录构建。旧 `target/persistence-sync-bench` ELF 保持原哈希。

## 停止、计数与失败口径

默认 `--stop-mode fixed` 保留。新增 `--stop-mode keep-callers` 只接受 `--pass latency`。N 是每 worker 的最低成功请求数，不是最终工作量。每个 worker 先完成真实请求、request/API histogram 和 mutation ledger 的记录，再恰好一次登记 N 阈值。最后达标者以 release 顺序发布共同停止时间；已达标者以 acquire 顺序观察该时间作为停止标记。因此不会出现其他 worker 已正常退出、共同停止时间还未发布的次序倒置。[冻结 harness](bench/main.rs)

所有实际成功请求都计入操作数、CPU 分母、角色计数、直方图及完整 bytes/版本恢复 oracle，包括达到个人 N 之后的额外请求。每 worker 的 actual operations、threshold 时间/登记序号、stop observed 时间和 end 时间保留。共同停止到最后 worker 完成的区间是 `stop.common_stop_drain_ns`；旧的 first-worker-end 到 last-worker-end 字段仍另行保留。达到第一个个人阈值后的额外工作区间不叫并发下降尾段。

更快的调用者会贡献更多真实请求和样本，不同引擎实际总工作可不同。这是请求加权的闭环人群，不是调用者等权人群，也不是与 v1 相同的固定总工作量。最后在途请求与调度仍然产生 drain，不宣称所有时刻都物理并行执行四个调用。

任何 API error、请求循环 panic 或取消都会发布共同 abort。setup panic 在进入 ready/go 前捕捉，并仍参与两个 barrier；出现错误的 worker 也返回进度，避免其他调用者永远等待无法到达的阈值。独立退出 guard 为异常 unwind 发布 abort。失败进程收齐 worker 后返回非零，只输出失败进度，不输出成功测量或 oracle。取消在请求边界协作执行，不会中断尚未返回的内核同步调用。

v2 还保存每次 RSS/PSS 原值及采样开始/结束时间，排除 memory_before，包含 worker join 后、CPU 结束前的末次样本。可逐点重建 sampled peak；采样仍可能错过两个观察点之间的瞬时峰值。

## 已完成的功能门

| 门禁 | 结果 |
|---|---|
| 双源 release、locked、offline 构建 | 通过；生产 src 与 v1 各自构建逐文件同 SHA |
| keep-callers 成功 smoke | 双源×3 workload×1/4 调用者×64 B，另双源×1/4 mixed_tx×4 KiB，共 16 条通过 |
| 默认 fixed 回归 | 双源各 2 条，共 4 条通过 |
| 失败/取消活性 | 双源各 error、request panic、cancel、setup panic，共 8 条预期失败通过 |
| 额外真实请求计数 | smoke 共 144 个阈值后额外请求，全部进入 role/hist/ledger |
| 内存采样 | 每次原值与时界一一对应，sampled peak 与逐点最大值一致 |
| 严格 Clippy | 基线与 S1 均 `--release --locked --offline -- -D warnings` 通过 |
| 数据清理 | 成功及负控的自有 WAL 均已删除，原始退出码/stdout/stderr/失败进度保留 |

smoke 为 N=32 的功能检查，全部标记 `ranking_eligible=false`，不能用于性能排名。所有构建/测试均持项目共享 flock。第一次编译只遇扩展 JSON 宏超过默认递归上限，失败日志保留；增加 `recursion_limit=256` 后双源构建通过，没有改变停止协议。[smoke 原始汇总](evidence/tail-v2-functional-smoke/summary.json)、[基线 Clippy](evidence/tail-v2-clippy-baseline.json)、[候选 Clippy](evidence/tail-v2-clippy-candidate.json)、[首次编译日志](evidence/tail-v2-build-attempt1-baseline.log)

冻结身份：

| 对象 | SHA256 |
|---|---|
| Rust harness main | `ffa2ecb2d73a72571abc0dc146056030e505886c06d31bb5cbe63581b04e858e` |
| 基线 v2 ELF | `807e009159a6406eefcce9e8078a3a7a26db41a194664c59273e9945c03444aa` |
| S1 v2 ELF | `a8d1ee8922e28f0235ed1caa19bdbf771aff5c2f52fad277d7ace56ce2d4455b` |

完整依赖、编译器、源与构建脚本身份在 [基线 build](evidence/tail-v2-build-baseline.json) 和 [候选 build](evidence/tail-v2-build-candidate.json) 中；计划另外绑定两份 build receipt、ELF、源、runner 与生成器身份。

## 24 进程预注册

每个 source/workload/threads/payload 仅一轮，不能声称重复确认。每个 active role 的 request/API 人群须在同一个进程内各有至少 100,000 实际样本才发布 P99.9；不跨来源、轮次、角色、pass 或边界合并。

| 顺序组 | 工作 | 调用者 | 每 worker 最低 N | 单进程最低人群 |
|---|---|---:|---:|---|
| 0 | mixed_tx | 4 | 100,000 | read 200,000；write/transaction 各 100,000 |
| 1 | changing_write | 1 | 100,000 | write 100,000 |
| 2 | mixed50 | 1 | 200,000 | read/write 各 100,000 |
| 3 | changing_write | 4 | 25,000 | write 100,000 |
| 4 | mixed50 | 4 | 50,000 | read/write 各 100,000 |
| 5 | mixed_tx | 1 | 400,000 | read 200,000；write/transaction 各 100,000 |

每组两种 payload（64 B、4 KiB）、基线与 S1 各一进程，共 6×2×2=24。组次序固定随机；同 payload 的两来源相邻且整组 paired block 持锁，来源次序按组交替。N 向上取 4 的倍数，所以每 worker 的共同前缀已保证最低角色人群；超出 N 后的比例按真实循环计算，不能把实际总数简单除以 2 或 4。[完整 argv 与最小人群](evidence/qualified-tail-steady-v2/tail-plan.json)

计划目录是 `evidence/qualified-tail-steady-v2`，双构建目标分别为两个 worktree 的 `target/persistence-tail-v2`。注册本身不运行子进程；只有生成器加 `--execute` 才执行。每个新 controller 输出目录会自动保存其精确 `run-source.py`，并逐进程在锁内重验 ELF。

## 独立复算

当前 [review_results.py](review_results.py) 对 fixed 与 keep-callers 保留独立分支。fixed 仍要求每 worker 恰为 N；keep-callers 要求每 worker 至少 N、阈值登记序号恰为 1..threads、完整时间链成立，并按每个 worker 的实际操作数重建角色。所有 HDR 桶、合格分位数、CPU 分母、内存逐点最大值、原始收据与全部配对统计独立重算。共同停止 drain 与旧退出跨度用不同字段报告。更新后的脚本回审旧 192 进程和 1,288 个配对统计仍无差异。[v2 验证身份](evidence/tail-v2-validation.json)

例如某个长尾组完成后，可以只读复算到一个新的文件：

```sh
python research/persistence-sync-concurrency/review_results.py \
  --matrix-only \
  --matrix evidence/qualified-tail-steady-v2/00-mixed_tx-t4 \
  --out evidence/tail-group-00-review.json
```

可重复 `--matrix` 逐组审查。输出文件必须不存在；脚本不覆盖测量、计划或旧审计结果，也不执行编译或性能进程。
