# 会话 F：同源码能力关闭研究，attempt 1 原始证据复核

## 结论

[Run 48788762120，attempt 1](https://github.com/nazozero/nazo-state/actions/runs/48788762120/attempts/1) **实验失败，原因是预定 AA 有效性门没有通过**。静态检查 30/30、full/reduced 两种生产构建、来源与 feature/profile preflight 均已完成。四种场景共 48 个 AA cell 全部保留；在第一个 AB fixture 启动之前停止，**48 个 AB cell 全部缺失**，因此不能计算关闭 Replication/Cluster/Sentinel 的吞吐、CPU、P99 或运行时内存收益。

此结论由原 driver final、全部直方图、服务 CPU/内存端点、调度计划和真实 ELF 独立复算得到。审查通过 4,889 项一致性断言，**不代表实验通过**。报告的 audit_passed 为 true，experiment_passed 明确为 false。

本轮测量时间为 2026-12-11 21:14:40–21:15:32（Asia/Shanghai；UTC 13:14:40–13:15:32）。时间来自 CI-runner UTC 锚点与单调时钟，不声称来自 clock 工具。

## 原始身份与保留范围

| 项目 | 实际值 |
| --- | --- |
| Harness commit | c952d6644c62ab1b317c27859aa894448fc99dc4 |
| Harness tree | 2cac90f3fbc564ef9a9585aecff6fd1ecfc9b042 |
| 两种构建共同产品源码 | b266f875110e982443b9a03512973e52739253b2 |
| 共同源码 tree | fdb8ed7628d349d3f605cf721b0860a52cf4f99a |
| GitHub job | 149995904359，attempt 1，failure；证据上传 success |
| GitHub artifact | 16524982466，pr158-f-modularity-48788762120-1 |
| 原 ZIP 字节数 | 32,856,925 |
| 原 ZIP SHA-256 | 3ca62aa59efdee1d5200c7769a5e027eb1a73915a92756c478464c89bcfc6550 |
| ZIP 原成员 | 787 文件，解压内容合计 157,373,718 字节 |
| 实际完成 | 48 AA cells，120 个 driver final，2,587,602 个 batch 样本，41,401,632 条命令 |

原包完整保留 full server、reduced server 和共享 wire driver，三份 ELF 都实际重新计算 SHA-256，没有用 hash 代替文件。原始 file-hashes.json 列出了另外 276 个依赖 rlib/so；这些文件由**原 CI uploader**按既定规则排除，未出现在 GitHub 原包中。两种构建的原 Cargo metadata、preflight 的实机 rehash 记录和 inventory 对它们一致，离线审查不能重新读取这些缺失的依赖二进制。

529 项产品源码 hash 在两种构建间完全一致，并逐项对照本地 Git 中的固定 b266 对象。Cargo.lock 也相同。原始 Cargo JSON 里的三个产品 artifact（core lib、service lib、service binary）与 manifest 完全相符，实际 feature 集合如下：

| 层次 | full | reduced |
| --- | --- | --- |
| Core | fixed-clock, json, key-watch, persistence, probabilistic, replication, search, timeseries, vector | 仅移除 replication |
| Service | cluster, default, probabilistic, replication, sentinel, timeseries, vector | probabilistic, timeseries, vector |

两种构建均为 Rust 1.100.0、O3、LTO-off、debug0、全局 CGU128、jobs2、incremental0，在相同绝对 source/target 路径顺序构建。其余依赖的 feature/profile metadata 与冻结字节 hash 相同；仅两个产品库 artifact 允许不同。完整 full/reduced service ELF 原文件大小分别为 75,785,976 / 71,452,120 字节；这只是冻结构建产物的文件长度，不能替代缺失的运行时 AB 内存样本。

## 独立复算结果

下表全部是**相同 full ELF 的 A2/A1 配对比值中位数**。每格 6 对；没有任何 capability-on/off AB 比值。

| 场景 | C | 吞吐 | CPU ns/command | 闭环 batch P99 | RSS 端点 | PSS 端点 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| GET | 1 | 1.008422062 | 0.993107354 | 0.963180323 | 1.004327483 | 1.005605477 |
| GET | 4 | 1.009472249 | 0.991025123 | 0.994092479 | 0.999446468 | 1.001825386 |
| MIX50 | 1 | 0.999187394 | 1.000438969 | 1.005597811 | 0.987733714 | 0.987356377 |
| MIX50 | 4 | 1.006382045 | 0.992138878 | **1.324063625** | 0.993945957 | 0.995229740 |

冻结门为吞吐/CPU 中位配对比值 [0.95, 1.05]、P99 [0.85, 1.15]，边界含等号。共 12 项门，11 项满足、MIX50/C4 P99 失败。RSS/PSS 没有添加新的门，也没有用资源数据抵消 P99 失败。

### MIX50/C4 六对完整 P99 反例

| Block | 实际先后顺序 | A1 P99，μs | A2 P99，μs | A2/A1 |
| --- | --- | ---: | ---: | ---: |
| 0 | A2 → A1 | 131.967 | 218.879 | 1.658588890 |
| 1 | A1 → A2 | 103.999 | 102.911 | 0.989538361 |
| 2 | A2 → A1 | 177.023 | 104.383 | 0.589657841 |
| 3 | A1 → A2 | 103.871 | 305.663 | 2.942717409 |
| 4 | A2 → A1 | 103.103 | 235.647 | 2.285549402 |
| 5 | A1 → A2 | 108.735 | 105.023 | 0.965861958 |

固定 seed 15820261211 随机排列每个 block 内的四种 case。每种 case 的标签先后交替，各有 3 对先 A1、3 对先 A2。对 MIX50/C4 抽出该 case 的序列可见 BAAB 型平衡，但不同 case 插在 block 之间；不能把整个实际时间线称为连续四次 ABBA。

A2 首跑的 block 0、4 和后跑的 block 3 都出现长尾，block 2 的长尾则在 A1。因此**单一“总是先跑差”或“总是后跑差”不足以解释全部样本**。按真实先后重定向后，MIX50/C4 的“后一次/前一次”P99 比值中位数为 0.977700159；该诊断不替代冻结的 A2/A1 门，也没有用于漂移扣除。六对和各个不利变化都保留，未筛选异常点。

吞吐与 CPU 也有明显单对变化：block 3 A2/A1 吞吐为 0.876252450，CPU ns/command 为 1.133943268；block 4 为 0.900322432 / 1.103543049。各 cell 的所有原值、配对正负号、最大/最小变化以及 RSS/PSS 均在 audit-result.json 和 cells.csv，原 summary 没有被覆盖。MIX50/C4 block 1 两个相同二进制的 PSS 端点为 12,658 / 10,463 KiB，说明单次内存端点同样需要谨慎解释。

## 计时、准备与资源诊断

每个 cell 都单独启动一个新 full server 进程，固定 owner CPU 0、maxclients=128、唯一数据端口。48 个服务 PID 与端口全部不同。实际 command 不启动 Cluster、Replication 或 Sentinel 配置，mode 为原生 Memory；数据通过 TCP 测量。

实机先同时保持 5 个连接，读取 CONFIG GET maxclients=128，并在每条连接上完成两轮 PING。所有 capacity 连接都在 driver ready 之前关闭。Driver 完成 resident/setup、4 批预热及准备状态检查后发出 ready；控制端收到所有 ready 才读 CPU-before 并释放 run。收到全部 measured 后读 CPU-after，再发送 finish 允许最终状态验证与直方图写出。48 格的原单调时钟事件全部符合这一顺序。

独立重算使用各 client 原直方图相加，而不是平均 client P99。每份直方图计数与该 client final batches 相符，合并结果逐桶等于原 pooled.hist；批次数 × 16 等于命令数。单客户端吞吐使用 driver measured seconds，四客户端使用全部客户端的 barrier wall seconds，和冻结协议一致。

全部 120 个 client 的实际计时为 1.000000074–1.000104922 秒；各 cell 的报告时长为 1.000002419–1.000987239 秒。每格合并样本为 34,370–70,674 批，四客户端中最小单 client 为 10,220 批，远高于 250 批门。没有样本不足或 5 秒截止造成的可报告性错误。

run token 的释放偏斜为 7.992–24.948 μs；服务 CPU 采样窗口为 1.000607954–1.001463259 秒。准备到全部 ready 为 10.623–125.724 ms。参数中继承了 settle_ms=500，但 standalone fixture 不执行 Cluster 的 settle 等待；本轮实际准备时间和四批预热如上，不能描述成“每格有 500 ms 预热”。

原记录显示 AMD EPYC 9V45，4 个逻辑 CPU、2 个可见物理 SMT 组。owner 0 与控制进程 1 是一个物理组；C4 的四个 driver 固定 [2, 3, 2, 3]，共同使用另一个物理组。允许 CPU sharing 是显式冻结条件。该拓扑可能影响尾延迟，**当前证据不足以证明具体原因**。

没有收集 CPU 频率、steal time、host 负载时序或每格调度/context-switch 轨迹。现有 cgroup 信息是启动时 root 路径的累计快照，并非每格对应的 host/作业 cgroup 时间序列；不能从其 nr_throttled=0 推断整个测量期间没有抢占或限流。直方图不保留每批发生的时间顺序，也不能定位长尾集中在预热后初段还是整个测量期间。

目前可排除的是原始计数不一致、池化 P99 算法错误、准备/最终验证被纳入所记录 CPU 窗口、样本量不足、两种产品源码漂移、错误 feature/profile 和 A/B 提前启动。没有发现必须修正的计时实现错误。存在受限 runner 与短测量窗口下的波动，但尚不能把“噪声”“冷启动”或某个系统性偏置认定为已证实原因。

## 下一实验边界

最小下一步是**预先声明一次独立的同协议复验**：同 c952、同 b266、同 feature/profile、同参数、同 seed 与轮序、同 AA 门。失败原包完整保留。第二次仍然在任何 AB 前检查全部 AA；如果再次不满足，就停止此协议的收益归因，交付两轮失败及测量限制，不持续重跑到某一轮碰巧通过。

根会话已在 [PR 评论 7621944909](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7621944909) 预先声明并触发该一次复验。本报告仅属于 attempt 1，不预判 attempt 2。

延长预热、改变先后执行方式、增加可见物理核或增添频率/调度采样属于有明确诊断目标的后续协议变化，应另行冻结和标明对比边界；不用于修改此次 AA 门或抹掉反例。没有乘用既有 Cluster health 性能数字。

## 原 ZIP 的原生 Git 持久化

原 artifact 按固定 ID `16524982466` 在同一 GitHub Actions runner 直接下载为
`raw/original.zip`。必须核对 32,856,925 字节、SHA-256
`3ca62aa59efdee1d5200c7769a5e027eb1a73915a92756c478464c89bcfc6550`、
787 个唯一成员及全部 CRC。不会重压、重打包、重组旧分片或运行归档中的二进制。
完整 ZIP、按精确 job ID 下载的原文日志和新收据由该 runner 的原生 Git 提交。
保存完成以 `../native-preservation/` 的成功收据和对应远端提交为准。

已有 `audit-result.json`、`portable-review-result.json`、`cells.csv` 和 GitHub 原始元数据
保持不变。前者包含真实 Git 对象对照，共 4,889 项检查；portable 版为 4,353 项，
不能把两者的覆盖范围混写。旧 `attempt1-preservation.json`、`publication-files.json`
只保留为历史收据，不代表当前原生归档的文件布局。

只读复核使用完整 ZIP；输出目录应预先存在，并与历史报告分开：

```bash
python3 -B review_raw.py --archive raw/original.zip --repo /path/to/nazo-state --output /existing/output/attempt1-audit.json
```

脚本会同时在输出目录写出 `cells.csv`。新工作流将复核报告放在独立的 run/attempt
收据目录，避免覆盖原审查。此流程不修改 harness、产品源码、阈值或性能数据。
