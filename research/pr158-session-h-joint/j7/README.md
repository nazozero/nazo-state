# H · J7 按需查询与稀疏统计的边界

**交 A 的额外增量只含 byneed**，对应 [e86b85c3](https://github.com/nazozero/nazo-state/commit/e86b85c3f37bcc1137d31d7666c667d359763a96)，基于 82ad8287 的产品树。实际测量树为 05ecf62d，crates 24135166，src 549945da。只改变 Stats 内部查询。INFO 未要求统计时无需取总计，不需要延迟分位时不读取直方图，LATENCY HISTOGRAM 先按原名字规则筛选再取条带。原子更新、错误处理、RESET 和默认配置不动。未把统计或命令执行放入后台队列。

## 655 六轮

每个格的吞吐为命令/秒，进程 CPU 为 ns/命令。独立列中位数，变化列为同轮比值中位数，快的轮数单列。查询驱动在使用多类命令后，单连接 P16 完成 4096 次连续查询。该小窗对调度敏感，服务进程 CPU 与整个客户端计时同时保留。

|查询|neat 吞吐|byneed 吞吐|变化|快的轮数|CPU neat → byneed|CPU 变化|
|---|---:|---:|---:|---:|---:|---:|
|INFO STATS|76,710|176,253|+104.69%|6|8,656 → 3,611|−58.81%|
|INFO COMMANDSTATS|53,470|76,018|+37.35%|5|14,372 → 9,983|−29.13%|
|LATENCY HISTOGRAM GET|62,219|105,620|+67.69%|6|9,144 → 2,488|−73.16%|

三项 CPU 均六轮降低。LATENCY HISTOGRAM GET 整批 P99 中位 374 → 426 µs，保留不利值。普通服务与嵌入命令 26 格仅 13 格吞吐上行，CPU 仅 10 格降低，P99 仅 9 格降低。TCP P16 GET 吞吐约 −1.1%，MGET4 约 −1.5%，MGET4 CPU 六轮都高约 1.5%。4 KiB P64 吞吐约 −2.4%。未发现配对中位恶化大于 5% 且超过同一 ELF 绝对偏差中位、六轮至少五轮不利的普通格。观测读取的改进不给正常命令授予加速或全面非回归资格。

## 有利和不利的变体

- quietlane 在 byneed 之上按实际使用的写入条带分配 Counter，碰撞仍用原子加。冷触达 60 类命令前后，单连接匿名 PSS 增量 284 → 48 KiB，8 连接 336 → 144 KiB。总 PSS 还包含刚触达的代码页。对 neat，TCP MGET4 CPU 815 → 857，+5.62%，六轮更高，同 ELF 绝对偏差中位 0.29%。不取。
- oneevent 再把已进直方图的那次样本同时作为调用次数，另留未跟踪期间的计数。单连接与 8 连接的匿名增量同 quietlane。四调用者 command GET 64 B 6.309 → 7.051 M/s，配对 +11.08%，六轮更快。单调用者 command SET 16 KiB 857,349 → 823,294 次/秒，配对 −6.70%，六轮更慢，CPU +6.55%，同 ELF 对应偏差 2.56%、3.21%。64 B 单调用 SET 批 P99 +5.55%，五轮更慢。观察到的回退不能直接归于某条指令。跨运行计数采样与清零的可见性也不自动等价。不取。
- 采用前复核过同一个实测 ELF 别名 self、命令族查询、二进制和重复过滤参数、非统计 INFO、切换 latency-tracking、并发调用和 RESET。每臂四个计数测试分别以默认和无默认特性在独立测试副本执行。编译、激活测试与计时分开。冷触达为 1 或 8 个连接顺次各跑 60 命令，附带读回断言。内存五列顺序为 PSS、匿名 PSS、RSS、匿名、私有脏页，单位 KiB，不能由此推断总常驻上界。

## 证据

[逐轮百分比与绝对值](cross.csv) · [查询中位](read-medians.csv) · [查询配对](read-pairs.csv) · [首轮触达](cold.jsonl) · [并发清零](reset.jsonl) · [嵌套和错误](oracle.jsonl) · [测试](tests.txt) · [源码和 ELF](release.jsonl) · [链接](linked.txt) · [Build ID](buildids.txt) · [环境](env.txt)。全量原始记录为同目录 JSONL。service 288，short 432，large 216，read 90，cold 60。每个 diff 都各自从 f8528fa4 起算，neat 复用 J5。不要串行叠加。测试副本引用 J3 中已有的独立断言，加选项以请求全部直方图，等价于原来的 totals()。仓库中不保存编译文件。

```sh
tools=research/pr158-session-h-joint
bash "$tools/replay-current.sh" "$PWD" /tmp/h-158-j7 j7
bash "$tools/controls/verify-report.sh" "$PWD" /tmp/h-158-j7
```
