# Worker R3 默认 CGU1：六组完整成对测量计划 R1

## 当前状态与固定来源

本目录是源码阶段的未绑定模板。没有执行构建、产品或测量；没有 artifact-pins.json。正常 O3 构建 run 48870209774 的实际 archive/manifest/ZIP 身份必须由 root 核验后单独绑定，才允许运行。预期 artifact 名从已发布构建 workflow 逐字推导，不表示它们已成功或已经下载。

| 项目 | 固定身份 |
|---|---|
| 产品基线 | d34931731a2aeb5585c93c7d323a76c079c8ea8c |
| 公共 parent | f602aeb3c2bc69f830d1f97d5749468acfe7d145 |
| parent tree | e424e5167752dbf1cd9c52a4c3486b8412f90a76 |
| Worker R3 | 80aaf7fcd61883f492adff2f0c9855a806c61883 |
| Worker tree | eebdc9d68bd735cd6240d6ecf27bbf521ab4ab27 |
| 正常构建 helper | bd6f1282a288c2b462e8b11db740664d2504517c |
| 构建 helper tree | 2d2b218fff9c9edfab8ba63b2fdfc7ac8b88c91f |
| 正常构建 run | 48870209774 |

R3 修正了共同测试的 retirement/lifecycle oracle，生产逻辑与该候选 R2 相同。本对照是 lazy worker + runtime-affinity capture 的独立候选；不包含 Completion 的 pending-count/首次 Arc 候选。不能继承 Completion、旧 D、CGU128 或 O0 性能结论。

root 已完成的独立 oracle 复核原件复制在 builder-provenance/worker-r3-oracle-root-review-r1.json，SHA256 为 8711a85208c0aac7c088b96763dfe19d54492f8b7a7b59e97854c087807ea9f5：父版共同 5 项、候选共同 5 项 + private 5 项实际通过；真实多 CPU affinity、fallback、收尾边界均有记录。它是 O0/debug1 正确性证据，依然保留 R2 223 pass/1 fail；这里没有重新执行这些测试，也不把它标成正常 O3 测量。

## 窄派生范围

原包是已独立复核的 completion-ci-measure-r2。1377 个窗口的 workload、case、顺序、预算、阈值、CPU 规则、错误和持久化判定全部保持。

- ordinary/ 四个文件、Lua 的 Rust driver 与脚本、五个 frozen-original 文件、owned_runner.py、verify_ordinary.py 字节不变。
- lua/run.py 只变自身版本 schema；verify_lua.py 只变对应 schema 字符串。run_cell、bounds、snapshot、validate_case 以及所有计时/协议/资源操作保持原文。
- ci-measure.py 只变产品身份、版本、workflow 路径和 c0 产品名；角色顺序仍 p0,c0,p1，所有控制、循环、清理和 archive 逻辑不变。
- artifact_import.py 只改固定 Worker artifact binding/CI builder schema 和说明文字。严格 Cargo JSON + 明确 cargo: 转发前缀的解析器保持字节相同；旧 R1 混行 parser 失败和 R2 纠正资料保留为历史。
- builder/ 是本轮实际构建 helper 的精确 14 文件映射。11 个非身份文件逐字继承 Completion builder，PLAN/build/common 按已发布 Worker builder 固定；没有在测量阶段修写构建器或原 manifest。
- builder-sources.json、products.json 和 source-pins.json 明确改变身份。原 feature marker、所有正常 dependency feature/profile 条目不归一化、不删除。

inherited-completion/ 及原 R1-to-R2/预算/parser 资料均明确是旧 Completion 的来源证明和失败历史，不能当成本轮 Worker 实际输入结果。static-checks 会独立核验所有未改代码、完整 1377 顺序和六组 job 合同。

## 六个独立 job，完整保留 1377 窗口

每 job 在自己的同一 CI 主机内运行 p0（父版）、c0（Worker）、p1（相同父版 ELF 硬链接）。每 case 三个 block，保留 c0/p0、c0/p1、p1/p0 三种对照。六个 job 不能跨主机合并、拼接或池化为同一配对实验。

| Job | Case 数 | 角色 × blocks | 窗口 |
|---|---:|---:|---:|
| lua-memory | 20 | 3 × 3 | 180 |
| lua-write | 20 | 3 × 3 | 180 |
| lua-sync | 20 | 3 × 3 | 180 |
| ordinary-memory | 33 | 3 × 3 | 297 |
| ordinary-write | 30 | 3 × 3 | 270 |
| ordinary-sync | 30 | 3 × 3 | 270 |
| 合计 | 153 | | 1377 |

Lua 20 cases 含 TCP/TCP4/Commands/request 的 EVAL read、EVALSHA SET-return-value、FCALL read，以及普通 MGET、MSET+MGET 对照。普通 workload 保留 GET/SET/NX-fail/HASH50/mixed20/mixed50/PUSH/queue8/queue8192 的原合法组合；TCP4 列表和非 Memory 的长队列仍按原 runner 排除。本套 ordinary 不包含 Native surface，不把它冒称新的 Native 性能实验。

原样保持 ms=500、min_batches=1000、max_ms=60000、blocks=3、seed=158 和每个 case 的 timeout/keys/value/key width/pipeline。普通 workload 是 keys64/value32/key8/pipeline16；Lua 保留各冻结 case 自己的参数。PUSH reset DEL、队列批次及 Lua workload units 的计数分母不变。只有原 workload，没有候选专用快速场景。

样本门仍是每 client ≥1000，不回填为 ≥10000。低于10000必须作为 P99 诊断限制另报。P99 是整个流水线 batch 的 nearest-rank histogram 桶上界；不是每命令 P99，不是冷启动 P99。全部 hist、回复校验、最终状态、退出状态、实际 masks 和原始资源快照都留存。

## CPU / 线程与冷准备边界

运行时读取允许的 logical CPU mask，前半作为 service/embedded mask，余下作为 clients mask；四客户端保留并发，即使共享 client CPU。记录实际 topology、server leader affinity 和原启动命令。没有声称物理 core 必然分离、旧 4+4 拓扑、宿主机独占，或新增逐线程 affinity 实测。

Lua 的五个原有资源观测点全部保留：prepare_ready、prepared、first_measured、ready、measured。对应构造/准备、首次调用、预热后、warm 测量边界；不新增同步点、不改变计时循环。

必须完整分析以下成本，不能只选择一个有利阶段：

1. prepare_ready 的进程累计 CPU、RSS/PSS、thread names/count：保留服务构造期间已经支付的成本。
2. prepared − prepare_ready：准备阶段 CPU，包括 EVALSHA/FCALL 可能在 SCRIPT LOAD/FUNCTION LOAD 阶段触发的首次 lazy 工作。
3. first_measured − prepared：首次实际请求 CPU 与原 first-call 延迟。TCP4 是一个新 runtime 中的并发首次请求波次，不是四个独立冷 runtime。
4. ready − first_measured：原预热阶段 CPU；measured − ready：原 warm CPU/逻辑单位及吞吐/P99。
5. first_measured 的累计 CPU与 prepare_ready 基线同时报告，避免把 eager 成本留在构造阶段、把 lazy 成本移进准备阶段后只比较 first-call 差值。

zero-Lua 线程是否消失由 Lua KV 控制的原 thread snapshots 检查：逐阶段记录 nazo-lua 是否存在，不把“没有执行 EVAL”直接等同于“没有后台线程”。普通 runner 只保留进程资源数值，不能凭它单独证明逐线程消失。不能只看 warm 线程数，也不能忽略首次恢复/创建成本。

CPU 口径保持 TCP/TCP4 仅 service process；Commands/request 包含 embedded driver。客户端 CPU 不包含在前者。没有新增全进程树 CPU、allocator 净额、完整 smaps 或进程退出后的 RSS 观测；这些限制不随 lazy 改动消失。root 的多 CPU oracle 证明不替代本轮每个 CI 主机的逐线程 affinity 采样。

## WAL 与失败边界

统一 4096 MiB WAL 预算、原估算公式、正常/失败路径全部不变。原 1024 MiB 预算的 17 个 Write/PUSH 短测失败保存在 budget-reference 和继承的诊断里，不能重标通过。4 GiB 使该合同的 PUSH cap 为5238（原1306），但不保证未来产品必然满足500ms；任何角色达到cap而未满500ms仍失败，不缩短时间、不降低样本门。

导入两侧真实 artifact 后，durable job 要求剩余空间 ≥ 2 × WAL budget + 2 GiB；Memory 要求 ≥2 GiB。第二份 WAL 空间覆盖已有失败复制路径，不把失败保存成本转移到别处。实际两侧 archive/import 大小由绑定与运行记录计算，本模板不写虚构峰值。角色别名和原始保全使用硬链接，保持同一 ELF 身份。

Write/Sync 不替换模式；保留 TCP4 的原实际组模式。全部 ACK/回复/最终状态与正常退出或 service SIGKILL 后真实 reopen 必须满足。FCALL reopen 必须保留原函数状态检查，不重新 FUNCTION LOAD 掩盖持久化问题。无 power-loss 证明。

保留所有正负窗口、cap/timeout/EOF/协议/进程失败和完整退出/cleanup 记录，不拼接历史6行前缀、不删除任何 adverse block。owned supervisor、server connection budget、进程组所有权和 quiescent 后归档条件全部继承已审 R2。清理未证实只保全安全 receipt，不扫描或杀未知进程组。

## 正常 O3 产物导入合同

只接收本轮 source/head/tree、helper bd6f1282、run48870209774 下的 parent/worker archive。严格绑定 archive SHA/字节、manifest/ordinary manifest SHA、外层 ZIP SHA/字节和 artifact ID。runtime action 下载已展开 artifact，不声称当场重获外层 ZIP；外层 ZIP 的身份来自 root 实际获取/stream 验证收据。

正常 core/service 都是 checked-in O3、ThinLTO、debug1、CGU1，没有service override、LTO关闭或 CPU特化。单个真正正常 Cargo lib+bin build 的 stream/stderr、first-party fresh=false、完整 normal feature/profile 闭包、三个实际 rustc argv、五个 driver link 命令和六个 ELF body 必须与原 manifest/库存一致。不是 Native-only --all-features，也不使用测试 rlib。

预期 Native 特性9项：fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector。预期 server 特性10项：cluster,default,json,lua,probabilistic,replication,search,sentinel,timeseries,vector。这是待实际导入验证的源码合同，不能把 O0 oracle 的 feature 输出冒称正常 O3 构建通过。

normal rlib 未随 artifact 提供时只能保留原 producer before/after 元数据，不能宣称依赖 body 重哈希。六个最终 ELF在每job导入时按真实 archive inventory 验证；p0/p1 必须同 inode 与字节，c0 相同路径长度别名。原 manifest 不修改，relocalized views 是单列新文件。

以下输入必须拒绝：未绑定/complete=false/null pin、其他 source 或 tree、旧 Completion schema/role、CGU128/O0/LTO变更、未知feature marker/差异、缺失/重复产物或不一致 body、正常 Cargo 流未知非JSON行、错误workflow副本、错误source hash和alias身份。严格 parser 的既有真实混行修复原样继承，未知行不能因Worker版本被静默忽略。

## 预先保留的反例方向

以前 Completion ordinary 的 Commands Memory SET、request Write PUSH，以及 Lua TCP Write KV read 与部分 first/prep/线程成本说明普通和冷态控制不可省略。它们不是本 Worker 候选的既有结论；本轮必须自身完整测量两父对照并保留反面。正确性与 CI 绿色不能单独构成性能接纳。三 blocks 和 A/A 也不是统计置信证明。

## 发布与绑定

publication-files.json 列明每一部署位置。workflow 必须同时发布到：

- tools/research/pr158_worker_ci_measure_r1/pr158-worker-measure-r1.yml
- .github/workflows/pr158-worker-measure-r1.yml

两个副本逐字一致，source-pins 包含 helper 内副本；ci-measure.py 会核对 active workflow。未绑定状态不应触发产品测量。

root 获取两侧真实成功 artifact 后，将 artifact-pins.pending.json 的精确 schema 另存为 artifact-pins.json：complete=true、source_pins_sha256=本包 source-pins.json 的实际 SHA，两角色分别填实际7字段。该新 binding 不在原 source-pins 中，作为独立只读输入在测量前后核验；不回写已冻模板、不修改计划或预算。README/收据需分别区分 source-only 冻结和实际 binding。

root 负责发布与实际执行。本作者只进行了源码复制/JSON与AST/顺序静态校验，没有导入runtime helper、执行编译器或产品。
