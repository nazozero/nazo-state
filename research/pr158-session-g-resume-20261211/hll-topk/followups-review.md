# PR #158 · 会话 G：HLL restored / TopK endpoints 独立复核

复核时间：2026-12-11 23:18:05 +08:00 / 2026-12-11 15:18:05 UTC。

两项研究已完成，两个候选仍未满足完整路径采用标准。HLL 恢复公共 decoder 后，EmbeddedCommands 的刷新退化仍然存在；TopK 精确概率端点虽改善大碰撞与 decay=1，也保留小碰撞、matched 和部分 Sync 尾延迟反面。保持候选隔离，不将研究 workflow success 当作性能通过。

## 来源与范围

|研究|产品提交|研究 run|原始 artifact|
|---|---|---|---|
|hll-restored|`ba452da7de0f9959eac6b16e0ad019e5a9db978c`|[48781112904](https://github.com/nazozero/nazo-state/actions/runs/48781112904)|16522572602，7,764,588 bytes|
|topk-endpoints|`4540bcad7ca718b87b9b03d1bcb7a20dcf34866f`|[48782200838](https://github.com/nazozero/nazo-state/actions/runs/48782200838)|16523641841，7,088,407 bytes|

原 ZIP 继续以既有 CI artifact 为原件；本目录不复制上传 ZIP。SHA256：

- hll-restored：`c66b296e1b645b000eed740d4bae3fed3a04ad48aa989b7436eb8d038f850f03`。
- topk-endpoints：`1caff1031d57a3d32db9c8f1593eaa9cf801fbf1e5540eb3c12ab00e79a32a09`。

共同基线为 `3207c15d75d926846fde6d3e368d4de81a4dca3d`。HLL 对照为该基线，候选为 e87→ba452；TopK 对照为概率缓存 `6f3e7a0807aafeb78c6c3f14b57a4218d0695649`，候选为 4540。独立比较各自同 runner 两臂，不乘跨实验比例。

实际 Cargo JSON 与冻结 manifest 均确认 Rust 1.100.0、O3/LTO-off/debug0/CGU128，core 八项及 server 五项完整功能集合、三种执行面。这个性能构建合同不同于默认发布 ThinLTO。实际 Git 产品补丁、完整 source-manifest 解析内容、所有 Cargo metadata、harness、driver、原始行与直方图均被核对。ELF 本体未包含于原 artifact，仅核对 runner 记录的身份与编译关联，不声称离线重新哈希 ELF。

原计划写明不能据此推断物理主机独占。A/A 为每格实测校准，不进行偏差扣除。TCP CPU 仅计服务进程；P99 为完整 batch 直方图 nearest-rank 上界，不是孤立命令 P99。

## 完整性

|研究|A/A 格|实际 A/B 格|保留未决格|原始观察行|逐测量重开行|独立 ACK 正控|
|---|---:|---:|---:|---:|---:|---:|
|hll-restored|33|27|6|768|216|12|
|topk-endpoints|36|33|3|600|264|12|

两包合计 1,368 条原始观察及全部直方图，480 条持久化测量重开。每包另外 24 格/48 行极短 smoke 只算功能观察；所有含未知指标的 smoke 比率原样保留，不算性能。独立 ACK 正控每包 12 项只覆盖既有 TS/TopK/KV fixture，不能说成 12 项 HLL 验证；只有 Native 控制核验含 RNG 的原生字节，Commands/TCP 的 RDB snapshot 不声称包含 RNG。TCP ACK 控制执行 SIGKILL 后重开；Native/Commands 控制为正常进程退出后重开。全部都不是断电证明。

HLL 持久化测量为 HLL 108 行 + KV 108 行（对照180、候选36）；TopK为 TopK184行 + KV80行（对照204、候选60）。实际最终状态校验、重开 checksum、逻辑 WAL 容量上界全部保持。

## 有效反面

比率均为逐对“候选/对照”后取中位数。吞吐越高越好；CPU、P99、PSS 越低越好。下表列出全部越过既定不退化容差的格，无剔除。

|研究 / 执行面 / 模式 / 负载|吞吐比|CPU/命令比|P99比|PSS比|越界项|
|---|---:|---:|---:|---:|---|
|hll-restored / commands / memory / hll-refresh|0.840661|1.189807|1.164111|0.994041|commands_per_second, cpu_ns_per_command, p99_us|
|hll-restored / commands / write / hll-refresh|0.870494|1.148780|1.115874|0.989157|commands_per_second, cpu_ns_per_command|
|hll-restored / native / memory / hll-missing|0.985378|1.014839|1.034483|1.062422|pss_kib|
|hll-restored / native / memory / kv-get|0.988114|1.012042|1.000000|1.068033|pss_kib|
|hll-restored / native / memory / kv-set|0.991669|1.008402|1.022635|1.055882|pss_kib|
|topk-endpoints / native / memory / topk-collision-small|0.913529|1.094652|1.199999|0.963375|commands_per_second, cpu_ns_per_command, p99_us|
|topk-endpoints / native / memory / topk-matched|0.944744|1.058564|1.091401|0.949243|commands_per_second, cpu_ns_per_command|
|topk-endpoints / native / sync / topk-decay-one|1.054328|0.574377|1.396757|0.979679|p99_us|
|topk-endpoints / tcp / sync / topk-collision-high|0.949314|0.881580|1.177816|1.014928|commands_per_second, p99_us|

HLL Commands Memory refresh 六对吞吐全部退化（0.823502～0.850530）；Write refresh 六对全部退化（0.859105～0.879904）。Memory 吞吐绝对中位数 147,194→124,019 commands/s，CPU 6,793→8,063 ns/command；Write 118,049→102,930 commands/s，CPU 8,470→9,715 ns/command。恢复公共 decoder 不能被认作已消除此反例。此 workload 每 batch 包含 DEL/PFADD/PFCOUNT 三条命令。

HLL 三个 Native PSS 反面对应约 3,594→3,805.5 KiB（missing）、3,733.5→3,924.5 KiB（KV GET）、3,753→3,962 KiB（KV SET）。原有绝对值及配对比均保留；不将其归因为未证明的布局、噪声或不同功能集。

TopK Native Memory 小碰撞四对吞吐全部更慢（0.892606～0.955851），matched 四对也全部更慢（0.934757～0.958828）。Native Sync decay-one 的吞吐与 CPU 改善，同时 P99 绝对中位数约 605.951→946.943 µs；必须将这个权衡单列。TCP Sync high-collision 四对吞吐中两对明显负面，不能删掉后再报告采用。

## 保留的收益

|Memory负载|Native 吞吐比|EmbeddedCommands 吞吐比|TCP 吞吐比|
|---|---:|---:|---:|
|hll-restored / hll-cached-dense|81.387605|11.203357|1.885805|
|hll-restored / hll-cached-sparse|3.179787|1.548559|1.067041|
|topk-endpoints / topk-collision-high|7.432124|2.933364|1.308740|
|topk-endpoints / topk-decay-one|31.926942|7.886766|1.946950|

这些改善是实际有效格的观察结果，不能抵消上表反面、替代未执行格，或与旧 TopK 概率缓存实验的倍数相乘。TopK cache 6f3 本身的已有有效证据不因本端点候选失败而被否定。

## 未决格与接续决定

### hll-restored

- commands / sync / hll-refresh：A/A 超界 p99_us，该格没有 A/B。
- commands / sync / kv-set：A/A 超界 p99_us，该格没有 A/B。
- native / sync / hll-refresh：A/A 超界 commands_per_second，该格没有 A/B。
- native / sync / kv-set：A/A 超界 commands_per_second, p99_us，该格没有 A/B。
- tcp / sync / hll-refresh：A/A 超界 commands_per_second, p99_us，该格没有 A/B。
- tcp / sync / kv-set：A/A 超界 p99_us，该格没有 A/B。

### topk-endpoints

- native / sync / kv-set：A/A 超界 pss_kib，该格没有 A/B。
- tcp / sync / kv-set：A/A 超界 commands_per_second，该格没有 A/B。
- tcp / sync / topk-decay-one：A/A 超界 p99_us，该格没有 A/B。

两候选已有稳定的普通路径反例，当前不需为了凑全通过重复这两个完整面板。后续如继续，应产生可解释的独立源码变更，再沿用既定反例及相邻普通路径做新的精确对照；所有新结论留给各自新 SHA，不覆盖本批结果。最终组合仍由会话 A 接合和验收。

## 可复现离线复核

从 CI 下载上表两份原始 ZIP，命名为 `hll-restored.zip` 与 `topk-endpoints.zip`；使用包含声明 Git refs 的普通仓库。执行：

```bash
python verify_followups.py --artifacts /path/to/artifacts --repo /path/to/nazo-state --output followups-review.json
```

最终执行通过 **41,250 项检查**。复核只读原 ZIP 和不可变 Git 对象，不构建、不运行负载、不修改分支。机器结果保留全部 AA/AB/smoke 格、所有配对比、绝对中位数、明确未决格和源码/二进制记录。初版复核器自身两次严格断言误配（本地 Git 默认7位缩写对比原8位；smoke实际1次预热对比误设4次）已修正为原冻结格式及原 smoke 策略，保留 `verify-v1-abbreviation.log`、`verify-v2-smoke-warmup.log`；没有改变性能窗口、4次性能预热、原始观察或采用阈值。
