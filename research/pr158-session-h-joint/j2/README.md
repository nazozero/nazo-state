# J2 · 可观测性与参数准备的独立对照

会话 H，655，2026-12-12 16:44:25–16:53:27 UTC。全部变体只在 A 的 3737fc35c8efe0d2ec1b2baa2989c8ba59e11959 上分别施加同名 diff。未叠加，未改底层 src 或 Cargo.lock。主线没有 EmbeddedCommands，不能拿直接原生 Store 的结果替代命令接口比较。TCP 与主线的数据仍见 [J1](../README.md)。

## 四调用者，共用同一个 EmbeddedCommands 与 ByteStore 的 command 接口

操作 | 吞吐 M/s 原→directory | 进程 CPU ns/次 | P99 µs/16 条 | PSS KiB | 吞吐逐对中位 | 领先轮数
---|---:|---:|---:|---:|---:|---:
GET 64 B | 4.9735→5.5371 | 766.0→699.1 | 18.08→16.71 | 8629→8543.5 | +8.44% | 5/6
SET 64 B | 2.7050→4.8758 | 1362.0→789.6 | 35.79→18.36 | 8452→8444.5 | +75.10% | 6/6
80% GET 64 B | 4.5940→5.3331 | 820.0→718.6 | 20.76→17.06 | 8941→8875 | +18.92% | 6/6
SET 4096 B | 1.6357→3.3143 | 1563.7→1105.4 | 64.82→30.73 | 10749.5→10715.5 | +109.53% | 6/6
SET 16384 B | 1.4154→2.4885 | 1645.2→1396.5 | 57.10→38.01 | 20121→20068 | +70.60% | 6/6

前四个数值列为各自绝对中位，逐对为同轮相除后取中位。相同程序重复运行 self/composed 的吞吐绝对偏移中位在这三项 SET 分别约 15%、10%、20%。16 KiB 的单轮最小收益仅 9.69%。调度等待也有变化，不把总收益全算作分配器内部竞争。样本涵盖全部方向，不能证明 PSS 降低。

- [directory](directory.diff) 先算连续参数字节总长，再一次申请，并复用每连接的数值偏移目录，超过 16 KiB 不保留。未缓存入参。单调用者[实际分配计数](events.jsonl)中 GET 的 malloc/realloc 约从 3/1 变为 2/0，SET 从 3/2 变为 2/0，request 从 2/0 变为 1/0。成本是每连接一个 Vec 及保留容量。单人 64 B command SET 的绝对中位仅 1.539→1.541 M/s，request SET 配对 −2.2%。仍需拆出单次预分配，不能先选保留目录。
- [scope](scope.diff) 缩短未启用 tracking 时的空保护，四人 request 混合 −7.42%（5/6 慢），CPU +6.3%。TCP PING 和 MGET4 的上升没有超过本组自对照波动。[bound](bound.diff) 分摊连接上下文的所有权操作，单人 command SET −7.41%（6/6 慢），TCP 混合 −9.9%、4 KiB P64 −12.4%，该组 P64 的自对照波动也大。两者不交付。
- [同一 ELF 单开关](options-pairs.csv) 只作归因。默认与关闭 off-cpu-tracking 比较，单人 request GET 539→361、SET 611→442 CPU ns/次，吞吐配对 +45.44%/+44.35%，四人 +36.82%/+30.06%，均 6/6。只关闭 latency-tracking 的结果小得多且有反向。CONFIG 的额外初始化也会影响 PSS。未改变产品默认或把关掉诊断当成等价提速。
- [PC 位置](pcmap.jsonl)与计数互证。composed 的嵌入式 command GET 有 515/2199 个采样点落在 libc getrusage，TCP GET 为 111/4245。采样在另一构建期间单独执行，只定位函数，不把 PC 比例当成可直接消除的时间。每次嵌入式调用进入一次诊断上下文，而 TCP 一轮能处理多条。CPU 起点在工作线程，慢命令判定在结束之后。事后从记录线程取样无法恢复起点。计数合并、脱敏参数的格式化和同一命令重复建探针可单独验证。

## 复核入口

[身份](release.jsonl) · [实链 ELF](linked.txt) · [时间](j2.log) · [控制](tests.txt) · [服务状态](wire.jsonl) · [完整执行脚本](j2.sh)。三臂各 428 项服务单测、12 项嵌入式测试通过。单独列出的 nots-ledger 为早期 H5 对两个 CI 超时的对照，不能并入本组。主计时期间无并行构建，api 段有一次在其他 CPU 执行的文件清单查询。没有独占宿主机。

完全保留 1,056 窗。TCP 240 窗与 J1 口径相同，另有短值 360、大值 180、A 原始单连接驱动 180、同程序选项诊断 96。服务的 P99 是一批响应，嵌入式是逐个调用共 16 次，均非逐条延迟。原始 api 尾延迟是 µs，CSV 已转为 ns，其他原始尾延迟是 ns。每组同名 jsonl 为原始数据，*-medians.csv 为绝对数，*-pairs.csv 为各轮百分比，TCP 无前缀。每次进程重新预填并验收返回值和终态。细节见 [驱动](../controls/sessions.rs) 与 [编排](../controls/session_panel.py)。

```sh
# 从 research/pr158-session-h-joint 目录复核现有原始数据
python3 -B report.py j2 composed,self,directory,scope,bound 01234567 1
python3 -B panel.py j2 composed,self,directory,scope,bound options short large api
# 重建需完整 Git 对象、匹配的 Linux CPU 编号及工具链。新 ELF 另记身份。
bash replay-panels.sh "$(git rev-parse --show-toplevel)" /tmp/h-j2-clean j2
```
