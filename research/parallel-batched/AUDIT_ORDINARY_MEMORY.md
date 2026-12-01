# Ordinary Store 守卫：已执行与独立审计

60/60 个进程完成，原 F verifier 的独立复验错误数为 0。构建、源码、计数、完整值 oracle、HDR 桶及逐 rep 比值均通过核对。**这次守卫不支持普通内存路径无回归的结论。** 4 KiB changing-write 的三个 throughput 配对均出现吞吐下降与 CPU/op 上升，其他格的波动也完整保留。

baseline 为 af3f425，S3 为 828c736；两者实际 Rust 1.100.0，9 个 ordinary Store / F client 文件指纹完全相同，记录的构建环境相同。

## 配对吞吐、CPU 与过程内存

以下为 S3/base，三轮**配对比值中位数 [最小, 最大]**。本表只用独立 throughput pass；RSS/PSS 为完整 acceptance 进程采样值。

| Workload / callers / value | Throughput | CPU/op | RSS | PSS |
|---|---:|---:|---:|---:|
| read / 1 / 64 B | 1.089 [1.017, 1.114] | 0.925 [0.904, 0.990] | 1.002 [1.001, 1.010] | 1.002 [1.001, 1.011] |
| read / 4 / 64 B | 0.916 [0.914, 1.046] | 1.091 [0.958, 1.103] | 1.001 [1.000, 1.008] | 1.001 [1.000, 1.009] |
| changing_write / 4 / 4096 B | 0.910 [0.820, 0.937] | 1.090 [1.056, 1.219] | 1.005 [1.001, 1.013] | 1.005 [1.001, 1.013] |
| mixed20 / 4 / 64 B | 0.782 [0.435, 1.617] | 1.259 [0.620, 2.274] | 1.001 [0.994, 1.015] | 1.001 [0.994, 1.016] |
| tx2 / 4 / scalar pair | 1.267 [1.219, 1.934] | 0.754 [0.529, 0.786] | 1.000 [0.994, 1.001] | 1.000 [0.993, 1.001] |

## 独立 latency pass

| Workload / callers / value | P95 | P99 | P99.9 |
|---|---:|---:|---:|
| read / 1 / 64 B | 1.089 [0.611, 1.175] | 1.000 [0.778, 1.000] | 1.050 [0.610, 1.108] |
| read / 4 / 64 B | 1.000 [0.996, 1.090] | 1.066 [1.000, 1.139] | 2.395 [0.929, 4.076] |
| changing_write / 4 / 4096 B | 1.008 [0.980, 1.155] | 0.979 [0.951, 1.568] | 1.116 [0.985, 2.907] |
| mixed20 / 4 / 64 B | 1.049 [1.002, 1.256] | 1.080 [1.017, 1.217] | 0.938 [0.545, 1.011] |
| tx2 / 4 / scalar pair | 0.962 [0.770, 0.978] | 0.906 [0.730, 0.916] | 0.176 [0.095, 0.184] |

mixed20 分角色尾部：

| Role | P99 | P99.9 |
|---|---:|---:|
| read | 1.080 [1.023, 1.114] | 0.957 [0.514, 1.037] |
| write | 1.048 [1.014, 1.158] | 0.682 [0.450, 0.995] |

30 个 latency 进程的 36 个有效角色样本群全部达到 100,000 次门槛，最小为 2,251,269 次；未跨角色、版本或轮次借样本。throughput pass 不产生尾延迟。

## 守卫判断与归因边界

- changing-write/4 callers/4 KiB 吞吐三轮为 0.819726、0.936678、0.909621；CPU/op 为 1.219116、1.056066、1.089870。三轮方向一致，不能发出无回归验收。
- mixed20 吞吐比范围 0.434685–1.617303，跨轮排序反转；4 callers read 的 P99.9 比范围 0.928699–4.076321，4 KiB changing-write 为 0.984522–2.907214。样本达标不等于跨轮稳定。
- 原 F memory 路径在 `acceptance/closed/main.rs:498–503` 选择独立泛型 Nazo backend，实际使用 ordinary Store；没有已核实的持久化 enum 热 dispatch 干预。源码相同不能证明性能零成本，也不能把差异未经干预归因给某项 S3 普通路径操作。
- tx2 沿用 F 的标量双键 +1/-1；payload=64 是配置字段，不是两个 64 B 字节值事务。
- 原 F 采用共同截止时间，throughput 每64次循环检查时钟；它不是 durable quota/common-stop harness，两个 harness 的绝对速率不合并。
- 固定1 s测量、0.25 s warmup、8192 keys、256 shards、CPU allowlist 0–3；未宣称物理核心独占或三轮构成所有负载验收。

## 来源

- 原 F verifier SHA-256 `20cfacd6179f76ae1fbd87bf55128bdfc3873308c81afa575799bf8897629dc4`。
- plan SHA-256 `11abb20680f585f6e483d6986cd56f51838022a318711aa19e34785f4362b0a0`。
- rows SHA-256 `3c59675ba46587fe52c4b627477eea4408b148230491730fdebb1fc05b756616`；pairs SHA-256 `a0d6145f20adfdadffe1fa5aff19d38b8c03f18911ad3fb139c2b19eb62ab346`。
- 原始目录 results/ordinary-memory/ 保留plan、build receipts、60份过程回执、rows、pairs及independent-audit.json；初始未测量构建回执保留为 `.initial.json`。
- 可复核脚本 audit_memory_guard.py 仅读取回执，不运行 benchmark。
- base ELF SHA-256 `6e944b8bfdba39d55d4e2dad752e58a322b90ae9935cc84e15d3a5cb598bc17d`。
- s3 ELF SHA-256 `b370dafabf59fb2e3475143c2414c13d1a6e0ebc171802c82ef97517aa7f0440`。
