# 四调用者开放到达强同步写

研究补件以 af3f425 和 #73 已固定的 gen-open.py 为输入。在隔离 checkout 内生成基准程序，仅改变验收驱动。4 个 worker 在各自 FIFO 中按绝对时间发起独立的 4 KiB 单键同步写。同一 worker 依序调用 API，至多一笔实际在途。到达计划与完成情况无关。每个 worker 拥有键编号模 4 等于其 ID 的键集，固定 seed 和 job 编号选键，成功写入时逐键切换两种完整字节值，跨暖机延续。可在两引擎重生同一预定到达与键序列。实际就绪/入队/ACK 时间需另行跟踪。此工作量沿用 #66 的改值语义，按 #73 的确定性日程选键。

## 从固定源构建

从本检查点所在仓库的根目录运行。以下命令建立独立研究 worktree。prepare.py 校验 HEAD、#73 生成器、生成的原始驱动和补件后的 SHA-256。默认从 GitHub 评论下载 1 段文本。已具备生成器时使用 --generator /path/to/gen-open.py。生成器仅在临时目录和指定 worktree 工作。使用已预备的 Rust 1.100.0 离线依赖。

```sh
handoff=research/49-sync-batch-bound/open-handoff
git worktree add --detach ../strict-open-research af3f425c13d345e168eddb91dec60ee53baee237
python3 "$handoff/prepare.py" ../strict-open-research
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 build --release --locked --offline --manifest-path ../strict-open-research/acceptance/Cargo.toml --bin causal-open --target-dir ../strict-open-build
binary=../strict-open-build/release/causal-open
```

## 目标实验

每次使用目标卷下的新目录，保留每一臂自己的数据直到验证结束。rate 单位为四个 worker 的总请求数/秒，应取同卷已测得两臂共同可持续的负载点。下列命令假设 binary、target_mount、matched_rate 和 duration_ms 已根据该设备设置。默认暖机 1 秒、1024 键、256 分片、seed 0x7130。两者均通过公开 API，Nazo 使用 DurableStore，Kevy 使用原版 AppendFsync::Always。Redis/Valkey 的服务路径可继续使用 #64 的严格配置收据，此适配器仅覆盖两个嵌入式引擎。

```sh
python3 "$handoff/one.py" "$binary" nazo-durable drained "$target_mount/nazo-r1" --rate "$matched_rate" --duration-ms "$duration_ms" > nazo-r1.json
python3 "$handoff/one.py" "$binary" kevy-durable drained "$target_mount/kevy-r1" --rate "$matched_rate" --duration-ms "$duration_ms" > kevy-r1.json
```

以 continuous 代替 drained 保留暖机队列，和排空后重定起点的 cohort 分开。保留原 #73 资格判定和快照括号。warm backlog 或超窗快照导致 CPU 置空。所有预定请求计入总体，输出截止前完成和排空后完成数以及 API、到达至启动、端到端三组 HDR 的 P95/P99。每组至少 100,000 次完成才报告 P99.9。CPU 包含截止后排空。每次收据给出在线全量读取、完全关闭后重开全量读取及错误数。连续负载取多个时段和多次配对，只用未插探针排名。实际批次及重叠用同一日程的诊断臂，达盘语义及物理故障需目标环境的独立证据。

可加 --raw 输出完整本地 JSON。若要产生 #73 的逐请求时间线，从相同命令参数直接执行生成 ELF 并传 --trace-file PATH --trace-max-records N，使用 CAUSAL_WARM_FENCE=1 选择 drained，continuous 时清除该变量。记录 worker/job、键、arrival、前次完成、生成、pacing、API 进入与返回的时间戳。在独立诊断进程把这些记录和实际 WAL 就绪/冻结事件关联。到达计划或 API 开始不能替代引擎就绪时刻。

[#73 开放驱动与栅栏](https://github.com/nazozero/nazo-state/issues/73#issuecomment-7304074025) · [af3f425 原开放驱动](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/acceptance/open/main.rs) · [固定闭环改值工作量](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/acceptance/closed/main.rs#L167-L177)

## 低到达速率下的栅栏自验

慢速绝对到达可使最后一笔暖机请求在名义窗口结束前完成。#73 原栅栏在排空后立即设新起点，原 unsigned 时移在起点早于名义窗口时会饱和为零，写出的 trace 仍会以名义窗口起点计算到达。首次 100/s 的功能运行确实得到零时移，未采集 trace，提前量无法从现存收据反推。改动只在此驱动上，控制线程等待暖机排空及名义边界，再读快照、设定新起点并放行测量。#73 已发布高频排空运行通过其正时移检查。

one.py 的 --trace NEW.csv 同时核对每项计划到达，并以每个 worker 的首笔 API 开始时间分别相对 run 起点与测量起点的记录，独立反算真实测量起点。smoke.json 记录 tmpfs 两引擎排空模式、Nazo 连续模式及修正前零时移负控。三次修正后运行均完成在线与重开全值核验。连续组 warm backlog 非零时 CPU 输出为空。所有记录只验证驱动及口径，在该挂载上不作设备性能、真实介质持久性或掉电保证推断。
