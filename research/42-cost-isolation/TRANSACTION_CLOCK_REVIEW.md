# 352140a 事务时钟控制：独立数值复核

结论：固定样本内无 TTL `tx2` 的 CPU/op 信号为 1/4 调用者各 5/5 有利；普通读写无一致收益。A/A 有较大波动，不能声称普通路径零退化，也不把 A/A 用作校正系数。此项仅绑定 `352140a` 的 native `[u64;8]` 控制，不包括此前 durable 编码 lazy、reader reservation 或后续 Vec/四引擎实验。

## 身份与完整性

- baseline `af3f425c13d345e168eddb91dec60ee53baee237`；candidate `352140a095a9ea7e0bea85356b6a6bca3704480e`；A/C 为同一 baseline 文件的两个模块定义，B 为 candidate。
- baseline Store SHA-256 `42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053`；candidate Store SHA-256 `08a7a773cfdcf80715d0385962c6bc7a077ed01e5281b3f614d3532dc18e503e`。
- native ELF SHA-256 `f15a1853729fcc996503e5ad0ea1274948113b7e869e90cfd9bd9888d6228efc`；Rust 1.100.0 / Edition 2024。源码、Cargo.lock、runner、prepare、内嵌 manifest 与 build/plan receipts 全部核对。
- 10 个不同 PID；每 1/4 调用者各 5 个独立进程；320 measured phase + 320 warmup phase；计时 API 操作 1,677,721,600，warmup API 操作 3,276,800。每次 `tx2` 算一次 API 操作，写两个键。
- 320/320 measured oracle 为真；每个 phase 对 16,384 个键验证全部值，计时后共检查 5,242,880 个键；同 PID/同 workload 的 8 个 phase 返回 checksum 一致。全部退出 0、stderr 为空；warmup 成功依据 source 验证流程与 complete 记录，原始 JSON 不另存成功 warmup 行。
- 320/320 phase 的 process CPU ≥50 ms；最短 79.859 ms。计时边界包括开始/结束 barrier；无每操作计时。原始 state 值未写入 JSON，本复核检查 oracle 代码和运行记录，未重放十亿级操作。
- 同 PID 的 A/B/C 复用克隆的 RandomState，source 比较实际完整 shard/bucket/capacity 布局后才开始；每个 phase 的已记录 fingerprint 一致。10 个 PID 的 route/bucket fingerprint 各有 10 个不同值，跨 PID 不假装使用相同 hash seed。
- worker 分别固定到 CPU `[0]` / `[0,1,2,3]`，10/10 记录 applied=true 且 setup 后所见 CPU 与请求一致；源码验证实际单 CPU affinity mask。协调线程允许 0–8。guest affinity 不等于独占物理 CPU；cgroup cpu.stat/cpu.max 在记录环境不可读，不能由缺失推断无节流。

## 独立配对计算

每进程/每 workload 用同一 ABBA 或 BAAB 四槽：两次测试 phase 几何均值 / 两次 A phase 几何均值。这里直接从整数 wall/process CPU 和相同操作数复算，再与原 runner 的 80 个 block 核对；没有导入 runner。下表为 5 个进程配对比值的 median [min, max]；末项是有利次数（吞吐 >1，CPU/op <1）。不混合 PID，不合并两对中的 A，不对 A/A 做除法校正。

| 调用者 | workload | B/A 吞吐；有利 | B/A CPU/op；有利 | C/A 吞吐；有利 | C/A CPU/op；有利 |
|---:|---|---|---|---|---|
| 1 | read | 0.996 [0.972, 1.052]; 1/5 | 1.004 [0.950, 1.029]; 1/5 | 0.986 [0.806, 1.205]; 1/5 | 1.014 [0.893, 1.184]; 1/5 |
| 1 | changing_write | 1.009 [0.859, 1.043]; 3/5 | 0.991 [0.959, 1.115]; 3/5 | 1.056 [1.002, 1.553]; 5/5 | 0.947 [0.666, 0.998]; 5/5 |
| 1 | mixed50 | 0.995 [0.925, 1.085]; 2/5 | 1.005 [0.975, 1.081]; 2/5 | 0.986 [0.924, 1.037]; 1/5 | 1.014 [0.964, 1.072]; 1/5 |
| 1 | tx2 | 1.245 [1.158, 1.266]; 5/5 | 0.805 [0.790, 0.863]; 5/5 | 0.987 [0.949, 1.049]; 2/5 | 1.013 [0.970, 1.043]; 2/5 |
| 4 | read | 1.054 [0.846, 1.143]; 3/5 | 0.931 [0.878, 1.322]; 3/5 | 1.009 [0.875, 1.508]; 3/5 | 1.012 [0.690, 1.152]; 2/5 |
| 4 | changing_write | 1.011 [0.689, 1.191]; 3/5 | 0.923 [0.873, 1.518]; 3/5 | 1.255 [0.778, 1.477]; 4/5 | 0.838 [0.777, 1.186]; 4/5 |
| 4 | mixed50 | 1.005 [0.945, 1.224]; 3/5 | 0.966 [0.806, 1.041]; 3/5 | 1.347 [0.984, 1.432]; 4/5 | 0.828 [0.710, 0.999]; 5/5 |
| 4 | tx2 | 1.231 [0.975, 1.388]; 4/5 | 0.832 [0.714, 0.943]; 5/5 | 0.991 [0.781, 1.735]; 2/5 | 1.028 [0.628, 1.171]; 2/5 |

### 必须保留的反向与边界

- 单调用者 `read` 为吞吐/CPU 1/5 有利，`mixed50` 为 2/5；不能把 `tx2` 的结果泛化为普通操作普遍加速。
- 四调用者 `tx2` 第 3 号进程吞吐比 0.974811，虽然该进程 CPU/op 比 0.943382；CPU 消耗与 wall 吞吐必须分别报告。
- 四调用者 `changing_write` 第 0/2 号进程分别吞吐 0.717047/0.689161、CPU/op 1.274252/1.517958；四调用者 `read` 第 1 号进程吞吐 0.845837、CPU/op 1.322117。它们都保留在原始数据与本复核 JSON，不按噪声标签删除。
- 同源码 C/A 亦出现单调用者 changing_write 吞吐最高 1.553049、四调用者 tx2 最高 1.734600；说明此次布局、时序和环境下的控制幅度很大，既不能拿它扣除候选退化，也不能借它证明所有候选差异都是噪声。
- 5 个独立进程补足了此控制的预定重复数；它仍是固定 native 值、无 TTL、同 executable 中保留三份 Store 的机制控制。没有 RSS/PSS、角色尾延迟、持久化或官方对手测量；不替代完整引擎/等合同的晋级证据。

以下列出全部候选反向进程号（每种调用者独立编号 0–4）；完整比值均在 JSON 的 `blocks` 与 `adverse_candidate_observations` 中。没有按结果排除任何 phase。

| 调用者 | workload | 吞吐反向进程号 | CPU/op 反向进程号 |
|---:|---|---|---|
| 1 | read | 0, 1, 2, 4 | 0, 1, 2, 4 |
| 1 | changing_write | 0, 3 | 0, 3 |
| 1 | mixed50 | 1, 3, 4 | 1, 3, 4 |
| 1 | tx2 | 无 | 无 |
| 4 | read | 1, 4 | 1, 4 |
| 4 | changing_write | 0, 2 | 0, 2 |
| 4 | mixed50 | 2, 3 | 0, 2 |
| 4 | tx2 | 3 | 无 |

## 实际时钟调用计数：另一个 executable

`transaction-clock-count/result.json` 的 8 个 cell 全匹配。每 cell 10,000 次完整 transaction API；计数器开启前完成构造、装载和 128 次 warmup。阳性对照 `Instant::now()` 实际计数为 1，避免把失效 interposer 当作零调用。

| cell | baseline CLOCK_MONOTONIC 调用 | candidate 调用 | 返回值 checksum |
|---|---:|---:|---:|
| 空声明 | 10,000 | 0 | 0 |
| 两个缺失键 | 10,000 | 0 | 0 |
| 两个无 TTL 驻留键 | 10,000 | 0 | 330,000 |
| 两个远期 TTL 驻留键 | 10,000 | 10,000 | 770,000 |

已逐条核对 api_calls、计数、expected、checksum、callback_verified 和 source manifest；ELF/interposer/源码/结果 SHA 与 receipt 一致。该诊断是单线程、无争用的动态库调用计数；`clock_gettime` 可经 vDSO，不能称作内核 syscall 次数，也不能用插桩程序执行时间估算性能收益。双 TTL 键证明本次执行每事务共同采样一次；不证明所有平台/所有近 deadline 调度行为相同。

计数 ELF `cced7d5d553a06d84cdb9b3d8d83e11bbfb50c43ab5cd8b58214652fb7229dcb`；interposer `e18b9041bc29a41af9ba5b40ac46a2fa6d9a64101fa67be78a261c764f0e951d`。

## 无历史 commit 时从 snapshot 复现构建

两套 `prepare.py` 当前都直接 `git show`，**没有自动 snapshot 回退**。它们只是重新提取源码的可选步骤：Cargo 的 `#[path]` 直接使用已经提交的完整 `sources/baseline.rs` / `sources/candidate.rs`，没有 build.rs 调用 git。历史对象缺失时应跳过 prepare；本复核提供只读 snapshot 校验路径，不修改已被 plan hash 绑定的输入。

从 `research/42-cost-isolation`，已安装 Rust 1.100.0 与锁定依赖缓存的环境可执行（此复核没有执行构建）：

```sh
python independent_transaction_clock_review.py --verify-snapshots
cd transaction-clock-control
cargo +1.100.0 build --release --offline --locked
```

计数 executable 同理可在 `transaction-clock-count` 目录直接 Cargo build；interposer 仍需该目录 README 的 C 编译步骤。缺少依赖缓存时需补齐依赖，和历史 commit/二进制制品是否存在无关。

## 复核产物

- `independent_transaction_clock_review.py`：只读原始证据、独立计算，默认仅写本报告与 `TRANSACTION_CLOCK_REVIEW.json`；不启动引擎、编译器或 benchmark。
- `TRANSACTION_CLOCK_REVIEW.json`：3,155 项断言通过，保留每进程的全部 80 个配对 block、16 个聚合 cell、affinity/计数及输入 SHA；未改动既有 `NUMERIC_REVIEW.*` 或任何 raw。
- 复算入口：`python independent_transaction_clock_review.py`。此报告不提前归因或推断后续 Vec / 公平四引擎公开 API 结果。
