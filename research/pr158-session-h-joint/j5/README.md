# H · J5 一条命令只由一处负责观测

交 A 审核的源码提交 [82ad8287](https://github.com/nazozero/nazo-state/commit/82ad82874597801826f85c285cbd109c6316f9e5)。655 上默认功能 release，Rust 1.100.0。hbase 为 A 的 f8528fa4，neat 为 hbase 加 [neat.diff](neat.diff)，self 与 neat 用同一程序。测量树 0ceeaf3c，提交时加入历史 J4 及清单，src、crates 与实测分别同为 549945da、c3df7162。其他变体仅在实验目录作对照。未改 main 或 PR 分支。本表仅裁决相对 hbase 的增量。main 没有这里的 EmbeddedCommands，不能把该层的收益直接算给原生 ByteStore。参见 [J4 的 main 对照](../j4/README.md)。

## 保留的工作

- 原参数切片先验长度和跨度，再按通过校验的总长申请一次连续区。复用 H 的 734efbe8。仍执行相同的 command 参数复制。单独计数的 65,536 次 64 B SET 中 realloc 131,074 → 2，GET 65,538 → 2。malloc 及 CPU 采样仍在 [events](events.jsonl) 中。
- 复用 A 的 2b6909b6 与 8adf6251。已发布毫秒不倒退，旧样本和相同样本省掉原子写。超时判定、等待中客户端、每次调用自己的时间返回值不变。
- TCP 和嵌入式分派已经拥有 Probe。把这个借用传到同一命令的执行处记录数据库与脚本位置，返回时仍由外层处理拒绝、额外回复和原有时长。旧内层在同一参数身份上会抑制重复统计，省掉的是空探针及检查。独立引擎调用与有独立参数的 Lua/EXEC 子项保留新探针，错误、取消、析构沿原边界恢复上下文。没有把拒绝、追踪、失效、ACK 或计数推迟到下一条命令。
- 该组合不带 J4 tally 的查询代价，不带异步队列。三个改动共同实测，不能把整组收益归给一个字段。A 如已集成时钟或容量部分，请只取缺失的改动。若 NativeCall 入口变动，按外层持有观测职责的原则重新核对。

## 六轮

绝对值分别取各臂中位数，百分比取同格同轮的候选除以对照再减一的中位数。吞吐单位百万指令/秒，CPU 为 ns/指令，P99 为一批的 µs。TCP 的 CPU 为服务端，原始数据另列客户端。PSS 是进程采样 KiB，包含执行程序。批次不等于单条延迟。每相邻两轮调换顺序，无删轮。

|路径|吞吐 hbase → neat|配对变化|更快轮数|CPU|P99|PSS|
|---|---:|---:|---:|---:|---:|---:|
|command 单调用 GET 64 B|1.949 → 2.100|+7.19%|5|513 → 476|10.31 → 8.49|7329 → 7447|
|command 单调用 SET 64 B|1.631 → 1.894|+16.21%|6|611 → 528|13.22 → 9.69|7209 → 7192|
|command 四调用 SET 64 B|3.138 → 6.003|+93.31%|6|1240 → 651|28.77 → 14.71|8306 → 8436|
|command 四调用 SET 4 KiB|2.074 → 4.912|+134.08%|6|1833 → 796|44.01 → 18.32|10398 → 10634|
|command 四调用 SET 16 KiB|2.029 → 3.749|+84.80%|6|1897 → 1043|44.24 → 23.70|20355 → 20404|
|TCP 16×P16 64 B GET|7.790 → 7.948|+2.52%|5|505 → 496|55.52 → 53.71|10155 → 10254|
|TCP 16×P16 64 B SET|6.945 → 7.098|+1.85%|5|562 → 552|59.42 → 58.65|9836 → 9767|
|TCP 16×P16 64 B 80/20|7.338 → 7.555|+2.85%|5|535 → 518|57.96 → 55.80|10418 → 10482|
|TCP 16×P64 4 KiB GET|4.122 → 3.884|−2.73%|2|916 → 980|310.59 → 327.74|45206 → 45197|

- 单调用 request GET 64 B −0.21%（3/6 更快）。TCP PING −1.18%（1/6），MGET4 +1.40%（3/6）。4 KiB TCP GET 同 ELF 配对绝对偏差中位 3.43%，两轮跌幅超过 10%。开启追踪的 4 连接 GET/MGET/混合吞吐 −1.52% / −1.56% / −1.16%。不能以 A/A 为由删除不利轮次。
- 在 service、short、large、api、active 共 35 格，27 格吞吐中位上行，25 格至少 5 轮上行。CPU 29 格降低，P99 26 格降低，PSS 16 格降低。未见某项中位恶化同时超过 5% 与该格 A/A 绝对偏差中位且至少 5 轮不利。此筛选是工程信号，不能推断统计等价或全部追平主线。
- [逐对绝对值与百分比](cross.csv)含每臂绝对中位数和逐轮差异，逐轮绝对值见同名 JSONL。service 384 个窗口，short 576，large 216，api 288，active 90，slow 108，read 72。带前缀的 medians、pairs CSV 给出各面板原始比较，service 使用无前缀的两表。各面板客户端和边界不同。

## 仍不推荐并入的控制

1. settled 在跟踪状态为空时省去完成动作，awake 另将登记放到启用支路。[机器码边界](tracking-elf.jsonl)显示原有空状态也经过 Read::finish 与 Drop。相比 neat，awake 有部分 request 收益，TCP GET 和 MGET CPU 有不利结果，未改实质执行的 PING 也变动。不能把重链接差异全部算成追踪成本。
2. leanlog 私有保存有界、脱敏的参数，在 SLOWLOG GET 时展开，取出 Arc 快照后在锁外格式化。阈值 0，每次记录，包含最后 128 条读回和 RESET，GET/SET 4 KiB/MGET 的吞吐逐对 +14.55% / +20.49% / +20.35%，CPU −12.87% / −18.64% / −17.28%。MGET 单次读回 794 → 831 µs，有 5 轮变慢。阈值 −1 的 SET 约 −2.88%。并行读者可延长日志对象寿命，先不与普通路径绑定。详见 [读回与重置](slow-pairs.csv)。
3. grain 让 Linux 域内的 CPU 起点样本短时复用，65,536 次 command GET 的取样降到 37,923。会跨会话改变区间，不能保留既有 off-CPU 边界。只计为诊断。flow 继承 J4 的额外汇总，保持原否决。

## 核验和重做

[release](release.jsonl)、[链接物](linked.txt)、[Build ID](buildids.txt)、[各臂测试](tests.txt)、[环境](env.txt)、[计数和重入](oracle.jsonl)、[内存控制](wire.jsonl)、[跟踪](tracking.jsonl)与[实测阶段](j5.log)。跟踪对照有 6 个程序含父本，Memory/Write-group/Sync-group 各 RESP2/3，每组 388 项，共 13,968 项含参考值，差异 0。另做 12 个 slow_cpu 控制、neat 与 awake 的测试专用副本各 16 项默认与 15 项无默认特性。性能仅代表此机短窗。没有硬件事件或冷盘证据。

从包含本文及引用历史的完整 Git 仓库执行。使用独立空目录，依赖 Rust 1.100.0、x86_64 Linux、Python、GNU binutils 和相同可用 CPU 编号。检查原始结果可以只执行最后一行。

```sh
tools=research/pr158-session-h-joint
bash "$tools/replay-current.sh" "$PWD" /tmp/h-158-j5 j5
bash "$tools/controls/verify-active.sh" "$PWD" /tmp/h-158-j5
(cd "$tools" && python3 -B contrast.py j5 service,short,large,api,active neat/hbase,awake/hbase,awake/settled cross.csv)
```
