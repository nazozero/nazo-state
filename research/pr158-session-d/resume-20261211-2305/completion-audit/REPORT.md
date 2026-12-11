# D：completion count 原始证据独立复算

**新环境复算完成：7,405 项检查，0 个错误。四次 exact 正例的证据有效，原 ZIP 仍缺两份工作流。** 本次从直接下载的原 artifact 和原生 Git 冻结对象重新计算；没有借用旧 12,983 项计数，没有运行产品、Rust 构建或性能实验。

复算时间：2026-12-11T15:13:07.981440+00:00。

## 身份与生产差异

- Parent：`e87a0011000a51d958f6ed5e1c817c24e2a9faba`；tree `cfcf69bb1b6d30200ec33f9b8e11e880e1bd67bf`。
- Candidate：`d5d228eece661e71526b4154a62ac390d3458260`；tree `158a4ff5f953822dd5df6d0c9a37b31086a3e5fc`。
- [原专项 run 48806086882](https://github.com/nazozero/nazo-state/actions/runs/48806086882)，job `150056698072`，artifact `16532138940`。
- 原 ZIP：5,374,803 B；SHA256 `e04d2756765fbec0947de72317a7561cc3abbc209adcf0af5ac69b99f25985e4`。本地重算与新读 GitHub API digest 完全一致。

完整 Git tree 对比只改变 `reactor.rs` 与 source-manifest；生产恰为三处 **+10/−1**。独立反向重建三处修改后逐字恢复父代码：本地 pending 从 0 开始；0 时跳过空队列 Mutex，非零沿用原 take；每个 Finished 第一条语句减一；dispatch 成功才加一。462 个产品/依赖清单路径与既有 eager 基线 `1267f682` 的 Git 对象一致。worker、queue、wake、Permit 与 eager 创建时点不变，没有共享原子或堆字段。

## 原始文件和源码完整性

ZIP 1,072 个唯一成员全部 CRC 通过。inventory 列 1,073 项，其中 1,071 个实际文件逐长度/SHA256 一致，另有 inventory 本体。缺失恰为父、候选各一份隐藏目录下的 `d-completion-count-correctness.yml`；各 1,722 B、SHA256 `bbb6fdfe2f5b0efe94c0cad025393ad0c60d3a00717cf03593d82cdf5cb1ce4d`。已从原生 Git 精确树分别读出到 `supplemental/` 并核 Git blob、原 inventory、source roster，**不改原 ZIP，也不称原上传完整**。

每臂 484 个留存源码项（原 ZIP 483 + Git 旁证 1）均重新核 SHA256、长度及冻结 Git tree 的 blob SHA1。共同 oracle、工具及依赖字节相同；source-manifest 各 2,430 行、除 reactor 行外逐项相同。所有留存构建输入均按 manifest 复核；没有下载、重新 hash manifest 中未包含在原 source snapshot 的旧研究归档 payload，因此本次不重复旧报告的历史 2,430 项全 payload 检查。当前源码与构建/执行证据均直接复算。

## 真实构建及执行

每臂从原 Cargo stdout 独立解析 **167 个 compiler-artifact**，全部规范化 target/features/profile 签名相同。四条产品 rustc argv 与 verbose 原日志完全一致；两个测试的 `CARGO_BIN_EXE_nazo-state-server` 接到同次 Cargo 产出的真实服务路径。冻结 gate 在测试后复核 test/server SHA，以及运行后全部留存 source SHA；成功 receipt 无 guard error。

实际为 Rust 1.100.0、产品 **O0 / debuginfo1 / debug+overflow checks / LTO-off / CGU128**。完整 server features 为 default、probabilistic、research-uring、sentinel、timeseries、vector；本代尚无独立 server lua/json feature。core 包含 fixed-clock、json、key-watch、persistence、probabilistic、search、timeseries、vector；omnilua/lua-stdlib 均含 coroutine/debug。

补全旧 profile 简写：167 项中 debuginfo0 有 25 个 build script、15 个 library 和 8 个 proc-macro，debuginfo1 有 116 个 library、1 个 bin、2 个 test。**不能只把 build script 写为 debug0 例外**。产品四条 rustc 命令的 debug1 结论仍成立。

| exact 名称 | parent | candidate |
|---|---|---|
| `protocol::lua_completions::eager_completion_ownership_preserves_normal_tcp_replies_and_reopen` | 1 passed，0 failed/ignored，63 filtered；2.13s | 同计数；3.43s |
| `completion_owner_change_keeps_public_embedded_storage_and_functions` | 1 passed，0 failed/ignored，4 filtered；0.20s | 同计数；0.18s |

四次各有真实 argv、named `ok`、唯一 summary、正耗时、exit0、无 timeout、空 stderr；29 条命令的原 stdout/stderr digest 全部相符。父两个测试完成后才构建候选，两个 exact 在各臂内顺序执行。以上时间是测试用时，不能当性能结果。

## 覆盖边界

TCP 每臂 RESP2/3 × Memory/Write/Sync：6 个初始服务及 4 个持久化重开服务。公开断言检查普通 SET/GET/PING、四轮×四重叠连接 EVAL/PING/EVALSHA/FCALL/GET 的完整有序回复、两次 INCR 的原子次序、正常 QUIT/EOF/reconnect。每个服务均须 SHUTDOWN NOW→空 EOF→5 秒内 child exit0。Write/Sync 重开核四键为12、共享键32，恢复函数实际 FCALL 返回13。

Embedded 同样双协议×三种存储，公开 EVAL/FCALL/PING/MGET 后核值；Write/Sync 正常 drop 重开核 4/4。**Embedded 重开后没有再 FCALL**，不增称这一入口的函数恢复调用覆盖。没有逐服务 PID/RESP journal；详细覆盖来自已核冻结断言与实际 named pass，不是假称逐包重放。

**未观察运行时 pending 值或 batch 大于1；重叠连接不替代此证明。** 本专项没有 dispatch 拒绝、worker panic、poller registration failure 的实跑反例，没有生产回退反例、强杀/断电、性能/P99/CPU/RSS、默认 ThinLTO、A 最新组合或跨平台结论。原包不含 ELF 本体；核的是 runner SHA/路径/编译绑定记录，没有在本机重 hash ELF。

普通 CI `48806086612` 仅额外新核元数据：correctness `150056696496`、release `150056697481` success；optimized/native-service skipped。未将元数据扩成普通日志或默认 CGU1 实证。

## 可复算产物与工具错误保留

- `receipt.json`：本轮机器收据，含 29 条命令、四次 exact、全部范围限定。
- `audit_evidence.py`：直接读取原 ZIP 与冻结 Git tree，不需解包源码或运行产品。
- `production.diff`、`api-metadata.json`、`api-artifacts.json`、`supplemental/`。
- `PRELIMINARY.md` 原样保留，表示新复算前的继承状态。
- `audit_evidence.v1.py` / `audit.v1.stderr` 保留首次浅克隆 `rev-parse SHA^` 不可遍历的工具错误；改读 commit 原字节确认 parent，没有更改浅克隆边界。
- `audit_evidence.v2.py` / `receipt.v2.json` / `audit.v2.stdout` 保留对 tree 输出格式、manifest 目录名与 package 名、host debug profile 的错误审计假设。修订依赖实际 Cargo package_id 与完整 profile 分布；未改变原始证据、产品或测试预期。

复算命令：

```sh
python audit_evidence.py --repository /workspace/scratch/62d50354bee5/nazo-state-d --archive /workspace/scratch/62d50354bee5/evidence/completion-count-48806086882.zip
```

本结果支持该精确候选的已执行正常生命周期正确性；**不提前建议性能采用**。pending>1 和异常分支仍由后续独立门决定是否需要补充。
