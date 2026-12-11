# Admission bounded-turn R3：默认 CGU1 的六组完整成对测量 R1

## 状态与来源

这是新的测量源码包，**尚未执行、尚未发布，没有性能接纳结论**。四个相关正常构建已由 root 获取并分别核验；本包绑定其中本候选的一对真实 artifact。原始 ZIP 未保留为本地完整副本；本地 acquisition/member-verification 保存了 root 对 ZIP CRC、每个完整 tar body 的 stream SHA 与原始小记录。原 ZIP 仍在记录的 GitHub artifact ID 下，过期日 2027-01-10。以后执行时仍须重新严格验证下载的 tar/清单/每个 ELF，不接受仅文件名相似的输入。

| 身份 | Parent | Candidate |
|---|---|---|
| Source | d504efec7a429511fa7094a7eac15f0ec21d88a9 | dff1b5af5e8619265f215ffd06c7012e63384b06 |
| Tree | 6953a83216733b544dfe80acae2cbf00c867d031 | c364cd0dd784c4e203f24eaecb0b6c735acc139d |
| Archive role | parent | admission |
| Artifact ID | 16574251773 | 16574369053 |

正常构建 helper `38ab53102b92da2d397ab198125e3b01d85820a8`，run `48882257590`，产品均以 e08 为基线。这是独立候选，不叠加 Worker、Completion、compiled-body 或另一候选的生产变更。`products.json`、`artifact-pins.json`、精确 14 文件 `builder/` 与原始 build schema 一致；不改原 manifest 的 source_hashes，也不扩大 reader 接受范围。

根侧正常构建复核副本为 `evidence/root-normal-pair-review.json`，SHA256 `5129b70b1b3393479bcfccedc0501723ae5d75aff41cf8f0625a0ee2aee331bc`。每臂实际 163 个正常 Cargo artifact、147 条完整 feature 合同、14 个 fresh local producer、138 条依赖身份记录与 10 个完成阶段，原 O3/ThinLTO/debug1/CGU1 合同已由该收据逐项核对。本作者只重新核对小记录身份、builder14 源 hash 与这些固定输入的关联；没有再次 stream 大 ELF，也没有把 root 的复核误称自己执行的构建。

## 仅身份派生；无 Worker affinity gate

直接来源为已审 `worker-ci-measure-r1`，其计量来自 `completion-ci-measure-r2`。本包只改变产品/schema/role/workflow/binding 和精确 builder14 的来源；正常运行代码逆向替换这些固定字符串后逐字相等。普通 driver/runner/verifier、所有 Lua 脚本、Lua Rust driver、原始五文件、owned supervisor、连接预算和整个计时/样本/错误/持久化协议均保留。

`lua/run.py` 和 `verify_lua.py` 只改匹配的版本字符串；`ci-measure.py` 只改产品身份、c0 标签、schema 与 workflow 路径；`artifact_import.py` 只改固定 artifact/CI schema 和说明文字。严格 Cargo JSON 与有限 cargo: 转发解析器不变。`builder/` 是已实际使用的本候选构建 helper，11 个非身份文件与原 Worker builder 逐字一致；PLAN/build/common 是本候选已冻结版本。

**没有导入 Worker affinity oracle，也没有让本次执行依赖其通过。** 现有进程 affinity 设置和记录属于测量合同，保持原样。旧 Worker/Completion 的真实失败和修订仍保留在各自原目录，未重标为本候选结果；新源码包没有复制它们的产品正确性结论。

## 六个独立 job：1377 个窗口完全保留

| Job | Cases | Roles × blocks | Windows |
|---|---:|---:|---:|
| lua-memory | 20 | 3 × 3 | 180 |
| lua-write | 20 | 3 × 3 | 180 |
| lua-sync | 20 | 3 × 3 | 180 |
| ordinary-memory | 33 | 3 × 3 | 297 |
| ordinary-write | 30 | 3 × 3 | 270 |
| ordinary-sync | 30 | 3 × 3 | 270 |
| Total | 153 | | 1377 |

每个 case/block 都是 p0、c0、p1 三臂；p1 与 p0 必须共用精确同 inode/同 SHA 的父版 ELF。角色目录等长。全部 1377 个预先固定顺序条目、六 job 的 case 列表、预算与参数逐字继承，并在源码冻结时独立重算顺序。

保持 `ms=500`、每 client `min_batches=1000`、`max_ms=60000`、`blocks=3`、`seed=158`，其他 pipeline/key/value/request/WAL/timeout 参数按旧计划逐字不变。低于 10000 个 batch 是尾估计的诊断限制，不自动改成失败门或提高旧阈值。P99 仍是流水线 batch 的 nearest-rank 桶上界，不是单命令 P99。

Lua 540 格覆盖 TCP/TCP4/Commands/request 的 EVAL/read、EVALSHA/SET-return-value、FCALL/read、KV/MGET、KV/MSET+MGET；后者每逻辑单位两条外层命令，不伪装单 SET。Ordinary 837 格保留 GET/SET/NX-fail/HASH50/mixed/PUSH/queue 合法组合与原计数。这里没有 Native surface，不称新 Native 面板。

六 job 使用不同 CI 主机；每 job 内配对，不能跨 job 拼接或池化。允许的 logical CPU mask 前半给 service/embedded、后半给 TCP clients，四客户端依然并发。记录实际可见拓扑和 masks，不声称物理 core 独占或旧 4+4 配置。

## 冷态、CPU、资源与持久化边界

五个原有 Lua barrier 原样保留：prepare_ready、prepared、first_measured、ready、measured。完整报告构造期间累计 CPU/RSS/PSS/线程、准备 CPU、首次命令延迟/CPU、预热 CPU、稳态吞吐/P99/CPU，不只选择 warm 阶段。TCP4 first 是共享 runtime 的并发首次波次，不是四个独立冷启动；不计算冷调用 P99。

TCP CPU 是 service process；embedded 包含 driver。资源快照和进程高水位不能被解读成完整堆分配或缓存退出后净释放；本包不新增 allocator 插桩、逐线程 affinity 故障门或退出后 RSS。原始较差阶段必须留在报告中。

统一 WAL 预算仍为 4096 MiB，所有旧 whole-value 估算和原持久化模式不变，保留 TCP4 实际 group 模式。导入后 durable 必须留出 `2×WAL+2GiB`，Memory 必须有 2 GiB，覆盖原失败 storage 副本和证据。超过 cap 而未满足时间或样本门仍失败，不缩短时间、不调整样本、不拼接重跑前缀。

所有回复、最终值、退出、正常退出或 service SIGKILL 后 reopen 都必须通过。FCALL reopen 不重新 FUNCTION LOAD 掩盖持久定义问题。无 power-loss 保证声明。owned PG/超时/中断/停止与 quiescent 后 raw 保全逻辑均为旧字节；未知进程不被清理。

## 严格正常产物输入

只允许本包两 source/tree/helper/run/role 的 archive；绑定 artifact ID、ZIP 和 tar SHA/字节数、Lua manifest 和 ordinary manifest SHA。actions/download-artifact 交付解包后的外层内容；job 内不谎称再次获得或核验 ZIP 本体，ZIP 身份依赖已保存的实际 acquisition。

每 job 仍重新核对完整 normal Cargo 流、actual fresh producer、准确 normal feature/profile、原 rustc argv、5 个 driver 链接、6 个 ELF body 与源清单。Native 九项 feature 不含 default；server 十项含 default。正常 rlib 未随 artifact 提供时只保存 producer before/after 记录，不声称测量时重新 hash 不存在的依赖正文。

`artifact-pins.json` 是单独只读输入，绑定本包 `source-pins.json` 的精确 SHA，并在执行前后检查；不在 source-pins 内形成循环。原 manifest 保留，equal-length role view 仅改变明确路径字段并另存。任何不同 source/feature/profile、缺失 pin、错 schema、未知 Cargo stdout、错 active workflow 或身份漂移都拒绝运行。

## 结果与未覆盖项

每 case/block 同时保留 c0/p0、c0/p1 和 p1/p0 的原始对照、完整 hist、协议、CPU、P99、RSS/PSS、冷阶段和全部失败。三块及 AA 是诊断控制，不是因果或统计置信证明；不把超出 AA 的坏格直接归因于噪声。

本面板没有主动触发控制激活、CLIENT PAUSE、MONITOR 或连接 KILL；它不能单独证明 Admission 的控制响应尾延迟、公平性或无饥饿。另行的控制实验设计独立保存，不能把它计入本次 1377 格。

## 发布边界

本包没有远端操作。`publication-files.json` 指定工具路径与两个同字节 workflow 副本：`pr158_admission_ci_measure_r1/pr158-admission-measure-r1.yml` 对应的 tools/research 路径及 `.github/workflows/pr158-admission-measure-r1.yml`。root 负责独立源审、发布与真正执行。当前收据仅证明源码窄派生和实际 artifact 身份绑定，没有执行/import runtime helper。
