# C 远端 artifact 独立审计合同

对象：发布提交 `a5f2d4a4d112bab4f4f2f9bc4e7e3f97eb2e1a19`，首轮 GitHub Actions run `48767846324`。本目录只做离线读取和重新计算；不修改研究源码、原始 JSON 或 ZIP，不编译、不启动服务。结果必须逐 job、逐 case 判断，不跨机器拼数，不自动采纳候选。

## 先检查证据身份与执行阶段

- 保留原 ZIP 的 SHA-256、GitHub run/job/attempt 信息和完整成员 inventory。原 runner 绝对路径只能映射到同一个 artifact 的相对路径，禁止尝试打开本地同名绝对路径。未展开的小文件可直接从 ZIP 按成员读取。
- `harness-manifest.json` 中每个文件需匹配 artifact 内实际字节，再匹配已发布提交；driver 是 `e2d42b…`，B-v1 builder 是 `469d2319…`。冻结 ELF/依赖按工作流未上传，审计其 receipts 链及闭包对应关系，不能声称在本地重新 hash 了不存在的 ELF。
- baseline 固定 `3207c15d75d926846fde6d3e368d4de81a4dca3d`；tracking/header/array 分别 `9e426c48…` / `f6b5e43d…` / `f8b1f203…`，tree、提交链和生产文件 hash 必须一致。父/候选使用同一绝对 source worktree；baseline 是全新 target，candidate 在真实父构建后清理第一方缓存；第一方三个 Cargo artifacts 都必须 `fresh=false`。
- 两角色的真实 Cargo feature union、rustc/Cargo 1.100.0、O3/LTO-off/debug0/CGU128、jobs2、锁文件和配置 hash 要一致。每个 job 一份 wire attachment，所有角色同一 wire ELF hash。
- 检查三个 wire 定向测试各运行恰好 1 项；父/候选各 network 101、tracking 45 全过。父 13/14 单元反例是独立证据，不能阻断或替代这些 gate。
- `fixture-prerequisite.json` 必须按实际 `tcp_wmem`、RCVBUF 重算。前置容量不足、编译/OOM、下载/离线依赖、超时、协议/恢复失败、性能门失败要分别分类。失败不代表性能零收益，也不代表产品失败。

## 性能完整性与统计

| Job | case 数 | A/A 行数 | A/B 行数 | 每版 smoke |
|---|---:|---:|---:|---:|
| tracking | 11 | 88 | 132 | 6 |
| header | 12 | 96 | 144 | 6 |
| array | 13 | 104 | 156 | 6 |

`ABBA`、`ABBAAB` 是每个两运行配对的首角色，分别 4 对、6 对。必须逐 case/pair/role/ordinal 核对原定顺序，不丢弃失败或慢样本。Smoke 仅功能，即使标记为 `reporting_gates_passed=true` 也不能用于性能结论。

每个性能客户端都要 `seconds >= 1`、`batches >= 1000`。每个客户端 `commands = batches × pipeline`；MGET 宽度不乘入命令数。总 commands/batches 等于逐客户端和。TCP1 吞吐分母是 Rust 测量循环时间；TCP4 是协调者从发 run 到收齐 measured 的墙钟区间，不能加总四个 client CPS。

逐客户端直方图 count 应等于该客户端 batches，合并后应等于 row batches。P50/P99 用最近秩 `ceil(percent × batches / 100)` 对应的直方图上界。P16 P99 是整批往返，不能除以 16；这是闭环负载，没有开放到达模型或 coordinated-omission 修正。

A/A 重算每对 B/A 再取中位数：吞吐、server CPU/command、client CPU/command、两者总 CPU/command 均在 `[0.95,1.05]`；batch P99 在 `[0.85,1.15]`。内存没有硬门。必须同时呈现全部四对方向和范围，因为中位数可能掩盖正反大幅波动。A/B 仅在对应 A/A 通过、自身每行时间/样本门通过时可审阅；这不是收益判定。保留全部六对比值与方向，不做 A/A 偏差扣除，不以六对宣称强统计显著性。

顶层 `completed_diagnostic_aa` 也可能由 A/B 时间/样本失败引起，要逐 case 重建原因。任何候选收益还需检查服务、客户端与总 CPU、P99、PSS 的代价及控制格，不能只挑吞吐。

## CPU、内存和持久化边界

- `row.cpu_ns` 已是 server **ns/command**。客户端原始 before/after CPU 可独立相减；检查 `total_cpu_ns_per_command = cpu_ns + client_cpu_ns_per_command`。
- 原始 server before/after CPU counter 和 TCP4 wall 起止没有持久化。只能检查记录值、恒等式与已发布计量代码，不能声称从原始计时器独立重算。
- client before 在全部 ready 和 spectator 检查后、server before 前；client after 在 server after 后、finish 前。额外 `/proc` 读取不进入原 server/wall 区间；客户端差值包括循环、屏障和短暂串行采样偏差。
- “总 CPU”只含 server 与被测 Rust clients，不含 Python 协调者/spectator 或全系统。RSS 求和会重复共享页，PSS 更适合驻留贡献；server peak RSS 覆盖 setup/warmup 生命周期，不是仅测量窗口峰值。
- 核对实际 CPU mask 不交叉、同 job boot_id/CPU/quota 一致；少于 8 个独立 core、TCP4 多进程共享 CPU、SMT 需如实限定可推广范围。
- `wal_file_bytes`/`storage_bytes` 在 reopen 前采样；最终 `storage-manifest.json` 在 reopen 后生成，不能要求两者字节和严格相等。正常成功 WAL 只保留 hash 并删除，是预定清理。Write/Sync 必须恢复验证成功，`effective_mode` 的 group 语义保持。
- 正常失败全目录应归档到 samples 下；工作流没有上传 `perf-storage/**`，硬超时或归档失败可能遗漏尚未移走的 WAL，需按原 ZIP inventory 明确缺失范围。

## 使用

`audit.py` 只使用 Python 标准库。输入 root 的选择性解包目录（含 `artifact-inventory.json`），自动按 inventory 读取原 ZIP 中未展开的小证据；也支持完整解包目录。输出写入本目录另一个 JSON，不改输入。

```bash
python3 /workspace/scratch/8dd9d871cc6a/artifact-audit/audit.py \
  /path/to/extracted-artifact \
  --repo /workspace/scratch/8dd9d871cc6a/nazo-state-c-study \
  --output /workspace/scratch/8dd9d871cc6a/artifact-audit/tracking-audit.json
```

退出码只表示离线证据一致性检查是否发现错误；实验失败和性能无效另列，绝不把脚本退出 0 当作优化成立。实际数据到达前没有性能判定。
