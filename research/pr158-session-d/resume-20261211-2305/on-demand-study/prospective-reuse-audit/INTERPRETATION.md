# 按需初始化研究：全 54 cases 结果解释清单

仅依据冻结 independent metrics reader 的静态字段准备。尚未读取 run
48854468538 的新结果。本文件不修改协议、工具或验收门；源身份仍由独立 source
reader 证明。以下路径相对于独立 metrics 输出目录（harness 的 compact/metrics）。

## 1. 先判定实际完成范围

- 同时检查 source、metrics、joint 三份实际收据；不能用工作流绿色、producer
  summary 或 source verified 替代数值 AA 准入。绑定同一 manifest、protocol
  raw/canonical SHA、study_head、run_id、download_provenance_sha256。
- metrics `receipt.json` 的 `status=verified`、`findings=[]` 才表示完整数值验证。
  `panels.AA/AB.numerically_complete` 要结合 observed_rows/accepted_cells（每完整
  panel 均 1728）、errors、finished_ns 阅读；complete_driver_reports 不是验收格数。
- `observed_outcome=AA-quality-inconclusive`：AA 数值完整，但独立重算的
  `panels.AA.all_AA_gates_passed=false`；AB 不存在且未启动。只解释同 ELF 的
  质量/顺序不稳定性，不形成候选改善或退化结论。
- `observed_outcome=complete-AA-AB`：AA 与 AB 数值完整，AA 全门通过，AA 完成
  早于 AB 开始，parent ELF 未变。此状态允许比较，不自动证明产品应采用。
- incomplete/invalid/partial：只报告实际前缀、ACK/验证和错误，保留原件；不能把
  缺项当成完整 AA 门失败。旧 origin/ 前缀与 demand-smoke/ 108 格从性能统计排除。

## 2. 输出定位

| 文件 | 内容与用途 |
| --- | --- |
| receipt.json | 完整性、独立门、身份指纹、各 panel 短结果、输出文件哈希 |
| cells.csv | 每格主要首请求/吞吐/P99/CPU/whole-cell、激活事件、恢复成本 |
| phases.csv | 每阶段 wall、driver/server/unique CPU、公开/成功 Lua ACK、sample capacity、RSS/PSS/threads |
| kinds.csv | 每阶段每命令类别 count/sum/min/max/P50/P99；避免混合分母掩盖成本 |
| windows.csv | I 的 3 个固定 index 窗口 × schedule/service/late，含迟发与跨窗口计数 |
| overlaps.csv | first/hot × send_to_ack/scheduled_to_ack 半开区间子集；保留实际 count |
| paired_primary.csv | 主指标每一对的 parent/peer/ratio、block/rep、first_role |
| cases.jsonl | 全部指标（包括阶段与内存）的逐 case 配对数组、median/min/max、6 block 中位数、两个 order strata |
| errors.csv / *audit-error.txt | 逐格与包级错误；部分输出不因错误被覆盖 |

所有 CSV 使用 comparison/family/path/mode/workload/block/rep/pair_index/order/role
定位。AA peer=同一 parent，AB peer=candidate。`cases.jsonl` 的
`metrics.<name>.parent/peer/ratios` 与 `pairs` 同序；ratio=peer/parent。
保留每对，使用配对 ratio 中位数，不以两个总体中位数之比代替。

## 3. 三个 family 必须同时比较的指标

| Family | 主要比较 | 不能遗漏的成本/边界 |
| --- | --- | --- |
| C18：24 对/格 | first_use_cost_ns；complete_cell_wall_ns；complete_cell_children_cpu_ns | first_request_ns；function 的 business_first_request_ns；driver_lifecycle_wall_ns；controller CPU；关闭/重开；冷后实际内存 |
| S24：6 对/格 | throughput_ops_s；measure_unique_cpu_ns_per_ack；measure_p99_ns | measure_actual_acks>=10000 且阶段>=5s；driver/target CPU 分拆；prepare/cold/warmup/verify/close/reopen 与 whole-cell 成本 |
| I12：24 对/格 | window_0/1/2_schedule_p99_ns；complete_cell_children_cpu_ns_per_workload_ack | 各窗口 service/late；first/hot 事件、spill、hot lateness、drain；overlap count；全生命周期/阶段 CPU 与内存 |

C 的 first_use 是最终业务 ACK 减原点：Embedded 原点为 constructor_start，TCP 为
controller before_spawn；FUNCTION 首次包含 LOAD+FCALL。分别保留两条请求延迟，
不将 24 次冷事件称为 P99，也不从 EVAL/FCALL 差值推导某个构造阶段耗时。

S 必须逐格保留 unused GET、已激活 GET、hot EVAL、hot FCALL；预加载/首次激活
虽不进入稳态分母，但在 phases 与 whole-cell 中完整披露，不能作为免费输入。

I 是单个同步 GET 连接按固定 200000ns 间隔计划发送，不是无限并发到达流。
三个窗口各按 index 固定 10000 ACK，不按实际 ACK 时间重分窗。同步队列积压要看
schedule→ACK 与 send→ACK 的差异、late_sends、sends/acks_at_or_after_window_end。
first/hot 的完整命令链、pulse_first_spill、pulse_hot_start_late_ns、
pulse_schedule_to_last_ack_ns、pulse_drain_after_last_schedule_ns 均须列出。

## 4. AA 与顺序层

每个主指标同时检查总体、parent_first、peer_first 的配对中位数，阈值原样：
C 三指标 ±10%；S 吞吐/CPU ±5%、P99 ±15%；I 三窗 schedule P99 ±15%、whole CPU
分摊 ±5%。S 两层各 3 对；C/I 各 12 对。对应
`cases.jsonl.metrics.<name>.aa_passed/order_strata/block_medians`。

AB 也列出两个顺序层、全部六个 block 和更快/更慢的对数，尤其检查总体正向而
顺序层反转。不能将 S 的 6 对或 C/I 的 24 对伪作完全独立样本；现有输出不提供
独立置信区间，不凭空声称显著性。AA 的边界是质量准入，不是 AB 的采用阈值。

## 5. CPU、内存、恢复的统一口径

- C/I 主 CPU 使用 complete_cell_children_cpu_ns（I 再除以
  pulse_actual_workload_acks：EVAL=30002，FUNCTION=30003）。它包含等待的整个
  子进程 family，含准备、关闭与正常重开；这是摊销总成本，不是隔离 Lua 指令成本。
- S 主 CPU 使用 measure_unique_cpu_ns_per_ack；另外列 driver/target。Embedded
  target 即 driver，只算一次；TCP unique=driver+server。complete_cell_parent_cpu_ns
  单独披露；complete_cell_all_cpu_ns=children+controller。绝不能再加 inner CPU。
- Write/Sync 检查 normal reopen 的阶段、终态及
  reopen_driver_lifecycle_{wall,unique_cpu}_ns、reopen_server_whole_wall_ns。
  不把私有 SAVE 失败恢复准入门描述为持久化 reopen。
- 内存逐 owner 比较 RSS/PSS/threads：phases.csv 的
  memory_before/after.{driver,server}.{rss_kib,pss_kib,threads}；配对细项在
  cases.jsonl 的 <phase>.memory_* 键。补看 cold_after_memory.*、
  pulse.first_after_memory.*、pulse.hot_after_memory.*、driver_lifecycle.memory_*、
  reopen_driver_lifecycle.memory_*。这些全在 cases.jsonl，不全在 cells.csv。
- cold open/first/business_first 的内存空值是延迟观测，不能当作零，也不能把冷后
  读数冒充构造边界。sample retained capacity 与进程 RSS 一起读；Embedded 包含
  driver 样本缓冲，TCP driver/server 分列，不把总 RSS 差解释为纯产品资源差。

## 6. 全矩阵结论格式

对 C18/S24/I12 全部 54 格逐格列出路径、持久化模式、工作负载、主配对变化、
顺序/分 block 稳定性、主要内存与完整生命周期取舍。吞吐 ratio>1 向好，延迟/CPU/
占用 ratio<1 向好；零分母 ratio=null 为不可比较。Overlap 子集不足 10000 时
P99=null，只陈述 count/min/max 等描述量，不能借大窗口总样本数补足。

不能跨 Embedded/TCP 或 Memory/Write/Sync 平均掉反例，不能只挑收益格。
任何吞吐收益须与 P99、CPU、内存、首次 ACK、关闭/恢复总账一起解释；完整 AAAB
也仅提供采用判断的证据，不自动构成帕累托改进。所有负面、零值、不完整和不确定
结论按原样保留，不为改善外观选择性复测。
