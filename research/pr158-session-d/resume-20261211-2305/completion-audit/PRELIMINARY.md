# Completion count：继承证据与当前重算状态

本文件是 **继承旧报告的预审摘要，不是本环境重新完成的独立审计**。
旧文件已实际读取，但环境重连后原目录不再挂载。第一次创建新审计目录因
ENOSPC 失败；当前环境已恢复空间，尚未取得原始 ZIP 和冻结源码。因此，
以下 `12,983 checks / 0 errors` 是旧审计报告中的结果，不是本轮新运行计数。

## 直接读过的来源

- 原报告：`/workspace/scratch/1eb3a89e1b7b/completion-count-audit/REPORT.md`
- 原机器收据：同目录 `independent-receipt.json`；实际查看其字段并读取报告。
- 原审计器：同目录 `audit_completion_count.py`；实际查看入口、读写文件及收据逻辑。
- 冻结收据：`/workspace/scratch/1eb3a89e1b7b/completion-count-freeze/freeze.json`
  和 `root-source-proof.json`。
- GitHub 专项 run：https://github.com/nazozero/nazo-state/actions/runs/48806086882

## 身份与旧审计结论

| 对象 | 身份或观察 |
|---|---|
| 公共父 | `e87a0011000a51d958f6ed5e1c817c24e2a9faba`，tree `cfcf69bb1b6d30200ec33f9b8e11e880e1bd67bf` |
| 生产候选 | `d5d228eece661e71526b4154a62ac390d3458260`，tree `158a4ff5f953822dd5df6d0c9a37b31086a3e5fc` |
| 旧本地同树映射 | parent `3c3b7fd1` / candidate `ceea96e8` |
| 专项 | run `48806086882` / job `150056698072` / artifact `16532138940` |
| 原 ZIP | 5,374,803 B；SHA256 `e04d2756765fbec0947de72317a7561cc3abbc209adcf0af5ac69b99f25985e4` |
| 旧审计 | 12,983 checks / 0 errors；四次 exact 正例有效 |

原 ZIP 有 1,072 文件，inventory 列 1,073 项，其中 1,071 项在包中且已由旧审计
逐 hash 检查，另有 inventory 本体。恰缺 parent/candidate 各一份隐藏目录下的
`.github/workflows/d-completion-count-correctness.yml`。旧审计从冻结 Git 另存
两个旁证文件：各 1,722 B，SHA256
`bbb6fdfe2f5b0efe94c0cad025393ad0c60d3a00717cf03593d82cdf5cb1ce4d`。
**原上传包不完整；Git 补充旁证不能追认成原包完整。**

旧报告确认 parent→candidate 只有 reactor.rs 与 source-manifest 变化，生产
reactor 三处 +10/−1：本地 pending 初始化；零时跳过队列 take，每个 Finished
首句减一；dispatch 成功才加一。worker、queue、sender、wake、admission
源码及 eager 初始化时点不变。该差异尚未在本环境重新完整验证。

## 实际运行范围（继承旧原始审计）

| exact | parent | candidate |
|---|---|---|
| `protocol::lua_completions::eager_completion_ownership_preserves_normal_tcp_replies_and_reopen` | 1 passed，0 failed/ignored，63 filtered；2.13s | 同计数；3.43s |
| `completion_owner_change_keeps_public_embedded_storage_and_functions` | 1 passed，0 failed/ignored，4 filtered；0.20s | 同计数；0.18s |

耗时是正确性测试用时，不是性能比较。测试实际 profile 为 Rust 1.100.0、
O0、debuginfo1、debug/overflow checks、LTO-off、CGU128。每臂原 Cargo
compiler-artifact 167 个。实际 server features 为 default/probabilistic/
research-uring/sentinel/timeseries/vector；本代尚无独立 server lua/json feature。
core 包含 fixed-clock/json/key-watch/persistence/probabilistic/search/timeseries/vector；
omnilua 与 lua-stdlib 均含 coroutine/debug。

- TCP 每臂 RESP2/3 × Memory/Write/Sync；六个初始服务、四个持久化重开服务。
  每次成功关闭要求 SHUTDOWN NOW、空 EOF、5 秒内 child exit 0。
  四轮×四个重叠连接验证 EVAL/PING/EVALSHA/FCALL/GET 有序响应、共享 INCR
  原子序、QUIT/EOF/reconnect；Write/Sync 重开核终值并实际调用恢复的函数。
- Embedded 每臂双协议 × 三种存储，经公开命令执行 EVAL、FCALL、PING、MGET；
  Write/Sync drop 后重开核 4/4 终值。Embedded 重开后没有再次 FCALL，不能
  增称该入口的函数恢复调用已被这个测试覆盖。
- 原始上传包不含 ELF 本体，仅有 runner 身份/Hash 与编译、绑定、执行记录；
  不称本机重新 hash ELF。原 stdout 没有逐 server PID 或 RESP journal。

## 明确未证明

运行时 pending 数值或 completion batch > 1 **没有实际观察**。重叠连接不能
替代该观测。dispatch 拒绝、worker panic、registration failure 不在上述两个
正常正例内；没有生产回退反例执行、强杀/掉电、默认 release/ThinLTO、性能、
RSS/PSS、最新 A 合流或完整 suite 通过结论。

## 当前另行读取的普通 CI 元数据

已通过 GitHub plugin 有界读取 run `48806086612` 的 jobs：correctness
`150056696496`、release-correctness `150056697481` 为 completed/success；
optimized-correctness `150056700584`、native-service `150056700671` skipped。
这里仅核验了 jobs/steps 元数据，尚未在本环境读取普通 CI 原始日志。
普通 release 的 workflow 标签不能代替实际编译参数证明。

## 下一步

取得原始 artifact 的直接文件传输结果与原生 Git 精确对象后，重新核 ZIP CRC、
inventory、原始测试记录、source/profile/ELF 身份链及生产差异；将新收据与
本文件分开，保留上述缺失文件和未观测范围。本轮没有运行 Rust 构建、产品、
测试或性能负载，没有修改远程分支或发协作评论。
