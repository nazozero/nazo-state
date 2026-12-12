# H · J6 原生接口与变长反例

655，基线 6b95449d，hbase 为 f8528fa4。直接链接默认库，未经过服务、诊断或命令适配。J5 的代码只变更 crates，不把 hbase 的数据称作 J5 新实测。H_INIT8=1、H_CORE=168，控制线程 CPU 30，工作线程从 168 起步长 2，独立键、同共享库实例，15 B 键。相邻轮反序，3 组 6 轮，28 格 × 6 臂 × 6 轮。same6 软链接到 hbase。原始文件见 [完整行](screen.jsonl)、[脚本](s6.py)、[绝对结果](medians.csv)、[同轮配对](pairs.csv)、[环境](env.txt)、[依赖与 ELF](release.jsonl)、[驱动 SHA](links.txt)。

|场景|调用者|main→hbase 百万次/秒|CPU ns|64 条 P99 µs|配对吞吐|
|---|---:|---:|---:|---:|---:|
|Native SET 64 B|1|41.69 → 38.30|24.00 → 26.12|1.53 → 1.70|−8.35%|
|Native SET 64 B|4|51.82 → 63.22|75.38 → 62.36|7.19 → 6.13|+20.90%|
|ByteStore SET 64↔65 B|1|42.11 → 31.87|23.76 → 31.39|1.53 → 2.01|−24.45%|
|ByteStore SET 64↔65 B|4|51.62 → 23.59|76.43 → 166.79|7.25 → 16.14|−54.25%|
|ByteStore 移出、校验、同步析构、重插|1|15.25 → 8.32|65.64 → 120.12|4.40 → 8.27|−46.05%|
|同上|4|16.40 → 9.17|240.00 → 429.83|22.08 → 36.67|−44.02%|

每格上表的六次配对方向一致。吞吐按完成组数，CPU 是整个进程，批 P99 取最慢线程的批分位。每 64 次取一组时间，包含该批计时开销，排序与末态复核在计时窗口之后。原始记录还含 P50、P95、P99.9 和进程 PSS/RSS。每臂独立中位与逐轮比值中位分开计算。短窗中调度可能影响结果。

## 三个筛选均停止

- extent 只读紧凑行长度并减少重复判断。单调用 Native SET +2.8%，但四调用 31 B SET −6.66%，两组都六轮同向。
- fixed 先走永久、等长可写借用。四调用 64 B SET +5.9%，单调用变长 −7.32%，均六轮同向。
- seam 把结构变化计费路径划出调用处。单调用 64 B SET +1.7%，取出整组 −2.97%，均六轮同向。

三份 diff 只供消融，未证明可独立采用。其结果不能解释变长或移出的大部分差距。独立 SIGPROF 诊断用默认服务构建的依赖，不和 direct 计时相混。两版在写保护进入与释放附近都有样本。hbase ByteStore 3036 个样本中 2662 在本 ELF，usage.rs:113 和 :231 为 500 和 506。main 为 2310/2674，mod.rs:282 和 :286 附近 567 和 542。[原始采样](pcs.jsonl)含 Native，取样时另有编译进程。采样不能给出因果周期或原子成本，[PMU cycles 被拒](diag.txt)。另见 [H5 的直接分摊反例](https://github.com/nazozero/nazo-state/blob/844119b8/research/pr158-session-h-embedded/fourth.md)。

```sh
tools=research/pr158-session-h-joint
bash "$tools/replay-direct.sh" "$PWD" /tmp/h-158-j6 j6
(cd "$tools" && python3 -B screen.py j6 s6.py hbase,same6,base,extent,seam,fixed hbase/base,same6/hbase,extent/hbase,seam/hbase,fixed/hbase same6)
```
