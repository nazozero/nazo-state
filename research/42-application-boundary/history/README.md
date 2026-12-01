# #71 与 #73 历史逐轮复算

运行 `python3 reconcile.py` 从本目录 CSV 重算吞吐、CPU 和同进程分段统计。加 `--mix-trace` 可从 #73 第 0 轮种子枚举 640 万笔请求，计算真正改变值的写入比例。两条命令均无需运行引擎。

## 记录来源与口径

`public-extract.csv` 保存 280 行。每行的 `source_issue`、`source_comment` 唯一确定公开 CSV 正文，可按 https://github.com/nazozero/nazo-state/issues/ISSUE#issuecomment-ID 回查。保留原始计数、纳秒和 KiB 整数。为统一字段，#73 的 `engine`、`operations`、`oracle_keys`、`sample` 分别写作 `arm`、`n`、`oracle`、`sample_every`。空列表示该摘录未提供或未使用的指标。

| 来源 | 本目录选取的负载 | 索引与原始记录 |
|---|---|---|
| #71 第一台 | 嵌入式 65,536 键的核心 read 和 mix20，cell 44、37，五轮，rate 与 tail | [索引](https://github.com/nazozero/nazo-state/issues/71#issuecomment-7303679510) · [原始 1](https://github.com/nazozero/nazo-state/issues/71#issuecomment-7303680627) · [原始 2](https://github.com/nazozero/nazo-state/issues/71#issuecomment-7303681491) |
| #71 第二台 | 四引擎部署面板中 Nazo / Kevy 两个进程内比较臂，cell 13、4，三轮，rate 与 tail | [索引](https://github.com/nazozero/nazo-state/issues/71#issuecomment-7303682475) · [原始 1](https://github.com/nazozero/nazo-state/issues/71#issuecomment-7303683479) · [原始 2](https://github.com/nazozero/nazo-state/issues/71#issuecomment-7303684051) |
| #73 两台 | fixed_work，read 和 mix20，三种长度，各六轮，无逐笔采样 | [原始 1](https://github.com/nazozero/nazo-state/issues/73#issuecomment-7304075663) · [原始 2](https://github.com/nazozero/nazo-state/issues/73#issuecomment-7304076644) · [原始 3](https://github.com/nazozero/nazo-state/issues/73#issuecomment-7304077482) |
| #73 第二台另一 ELF | touch_segments，read 和 mix20，各六轮。长程内分段，独立短程与控制线程全表预读 | [原始](https://github.com/nazozero/nazo-state/issues/73#issuecomment-7304080202) |

#71 的每次运行使用 Rust 1.100.0、Edition 2024，同一天然键集、256 分片、四个调用者、16 B 键、64 B 值，预装 65,536 键，再由预装线程使用取所有权的读取接口顺序读前 8,192 键。普通命中在锁内借用并检查长度、键、版本和尾字节。混合负载中所有调用者可写同一键。Nazo 将 `Vec` 克隆移交给 `insert` 并丢弃旧值，Kevy 调用 `set`；读路径分别调用 `read` 与 `get_with`。每臂单独进程。每轮后检查全键终态。rate 不逐笔计时；尾延迟在另一次等工作量运行中采集。第一台核心 6,400,000 笔，第二台核心 131,072 笔。[驱动、适配器与命令](https://github.com/nazozero/nazo-state/issues/71#issuecomment-7303669906)

## 可复算的结论

- #71 第二台混合每臂吞吐中位为 8.969 / 13.029 M/s。两项相除得到 0.688，三轮先逐对相除再取中位得到 0.809。两个数字来自相同的六次无采样进程运行。普通命中也是同面板、同三轮，逐对中位 0.767；实测 P99.9 比在普通命中和混合分别为 0.906、0.919。
- #73 第二台的固定短程中，read 和 mix20 各六轮的调用线程 CPU 均高于 Kevy，长程各六轮全部翻转。短程 read 的 12 个引擎样本全部记录零次 worker 轻缺页；四线程活动期间墙钟减线程 CPU 之和在 Nazo 每请求仅 0.049–0.074 ns。第一台短程的方向相反。
- 定义 W 为最晚 worker 从共同开始时刻算起的墙时，U 为四个 worker 的线程 CPU 之和，D 为驱动测得的四个 worker 活动时段墙钟与线程 CPU 正差之和，n 为总完成数。逐次分解为 W/n = U/(4n) + D/(4n) + (4W − U − D)/(4n)。最后一项包括起跑差、较早完成线程的剩余时段及计时边界误差。它不能单独识别调度、缓存或硬件原因。第 2 台 1,048,576 笔混合，Nazo 减 Kevy 的三项逐对中位为 −2.958、约 0、+8.018 ns/请求。这解释了为何多线程吞吐与调用线程 CPU 可以反向。各项中位数不能直接相加代替总差中位。[计时边界](https://github.com/nazozero/nazo-state/issues/73#issuecomment-7304073158)
- #73 的另一 ELF 在四个调用线程长程中的首 131,072 笔、中间至 1,048,576 笔、剩余操作上分别得到 read 的线程 CPU 比 1.090、1.075、0.931 和 mix20 的 1.039、1.065、0.863。此 ELF 在首个线程 CPU 边界之后还创建 free / bare_api 两个诊断直方图，所以首段不是纯 API 执行。普通 fixed_work ELF 没有这对额外直方图，仍有工作量反转。全表预读也由控制线程执行，不能代替四个实际工作线程的预热。[分段驱动](https://github.com/nazozero/nazo-state/issues/73#issuecomment-7304074863)
- 混合写入对同一键总是提交相同的版本 1 字节，初始为版本 0。按固定种子精确枚举 #73 第 0 轮，三档 131,072、1,048,576 和 6,400,000 笔中重复写相同字节占写入的 17.224%、69.948%、94.875%。内容变化次数等于至少写过一次的不同键数，与不同线程的交错次序无关。数据说明工作量增加也改变了值变化的比例；它不证明引擎可跳过同值写，亦无法解释纯读排序反转。

历史结果描述该合成应用与公开 API。每台的闭环记录使用 guest CPU 亲和性；缺少宿主物理核独占、PMU、缓存未命中与调度事件。来源没有独立真实业务流量或可回放生产请求。控制同一 131,072 笔后缀及完全相同的初始数据，对照工作线程是否已执行同形路径，比独立重复一遍长度扫描更能判别启动状态。混合负载另行核对同值与改值比例；需要跨键并发时使用确定性冲突顺序或等价的状态校验。[环境与构建收据](https://github.com/nazozero/nazo-state/issues/73#issuecomment-7304072358)
