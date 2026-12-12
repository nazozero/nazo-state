# TimeSeries f1 / 9c1 组合正确性重跑

本套件当前是未执行的源交付。冻结 common 为 `f1b59373a5bdf80f66356704ddfb9b82a5a06b51`，candidate 为 `9c1e50f2120936f48e332957222ed827c9daa4a6` / tree `f5cecd37d457a888b1d302a7f04124f5e0aab5bd`，后者的直接 parent 为前者。后来推进的 PR head 不能沿用这里的身份或结果。本套件不发布 ref，不合并 PR。

## 复用与唯一新增组合

| Profile | 实际现有选择 | 预期正例 | 预期失败 | 真实 peer |
| --- | --- | ---: | ---: | ---: |
| full-green | 3 publication fence；12 native/transport；2 count/alignment；1 transaction deadline；3 native TCP；2 capability；1 embedded | 24 | 0 | 102 |
| timeseries-green | 同一组无 Lua/Cluster 构建：11 native/transport；2 count/alignment；1 transaction deadline；3 native TCP；2 capability；1 embedded | 20 | 0 | 102 |
| disabled-lua-green | `--no-default-features --features lua`：TimeSeries 缺席下 3 capability TCP 和 1 embedded | 4 | 0 | 0 |
| full-red | 同一 candidate 只反向移除已冻结 1,299 B 私有 native fence 生产补丁；3 个共同 publication-failure oracle | 0 | 3 | 0 |
| timeseries-cluster-green | **新增依赖组合** `--no-default-features --features timeseries,cluster`：3 publication fence、3 native TCP、2 capability、1 embedded | 9 | 0 | 0 |
| 合计 | 精确名单在 plan.json | **57** | **3** | **204** |

前四行完整复用已执行 bbf/7f 的 48 正例、3 预期失败、204 peer 合同。full 的 12 个 native/transport 比 timeseries-only 的 11 个多一个 `cfg(lua)` script-context 拒绝测试；不能将这个差别解释为 Cluster coverage。第五行专门验证无 Lua、TimeSeries 与 Cluster 并存的模块依赖，不能称为“旧合同仅换身份”。它没有重复纯 codec/transport 单测，也不增加第三次 102-check peer。

没有改测试或产品 oracle。十个相关 Rust oracle/fixture 源文件与历史 7f 逐字节相等；protocol/mod.rs 保留 f1 的 diagnostics 模块。`probe.py`、`wire.py`、`owned.py` 与实际旧门禁使用的冻结正文逐字节相等，原 run-gates / run-peer-contract / GATES 文档以 historical/ 保留，旧回执只保存其身份作为来源，不能当作本次通过。

## 覆盖与边界

真实 native TCP 的三项包含 RESP2/RESP3、DB0/DB7、TCP 与 embedded 精确对照、staged EXEC/expiry、Write/Sync 中已 ACK 的 open-bucket 状态重开。embedded capability 在 Memory、Write、Sync 上分别执行 command 与 request。重开覆盖是进程重开保证，不是新添加的断电或 fsync 故障证明。

原 peer 合同在两个 fresh owned 服务上验证 AUTH、错误密码、AUTH 后 SELECT、named caller 的远端 ACL、超过 2^53 的 native 整数时间戳、LATEST、TTL、只读 DUMP 不变、分布式 EXEC 拒绝和普通 SET/GET。只有 outer shard 完成顺序归一化，RESP 类型、标签、样本顺序、整数和数值保持 exact。

transport 门禁保留 unknown/version 才可 fresh legacy fallback、终止型 disabled/执行错误不 fallback、SELECT 错误不退到 DB0、同一绝对 deadline 不重置；transaction 门禁检查排队绝对 deadline。count 门禁检查裁剪和实际保留容量。publication 负例仍只撤掉 native entry 的可用性检查，旧 topology 同锁读取、入队与收集 fence 和共同测试不变。三个 red case 必须实际退出 101，且准确在 `native entry:` 断言失败；编译失败、超时、零测试、其他断言或进程崩溃都不能替代负控。

这些 oracle 动态覆盖已经出现的 publication fence；没有新增扫描中途才 raised fence 的 interleaving 测试。旧 legacy fallback 的 >2^53/LATEST 限制不能由 native 路径通过推翻。

## 执行与产物身份

这是历史 O0 正确性配置：Rust 1.100.0 精确 compiler commit、CGU256、debug0、LTO off、jobs1。它与正常 O3/CGU1/ThinLTO helper `63db13bf5bec51e406931ea0154406cb1e3a6e05` 分离，不能产出性能验收结论。

便携入口替换了旧机器绝对路径。同 profile 需要的 no-run 目标合在一次 Cargo invocation，只减少重复编译；测试名单、执行参数和 feature/profile 不变。先从 Cargo metadata 找到本仓 local packages 并显式 preclean，再要求每个 local producer `fresh=false`。每个选定执行产物要求精确 source 路径、feature roster、O0 profile、唯一实际 rustc argv、CGU/LTO/codegen 参数和真实 ELF magic/全体 SHA256。实际 test ELF 和 TCP service 在对应执行前后核对，成功编译的 ELF 在第一个功能测试前留存，使后续功能失败也有机器码证据。

每次 libtest 先执行真实 `--list`，准确核对非零数量及完整名称，再 `--test-threads=1 --show-output`。不接受只匹配 selector 的“0 passed”。完整 source HEAD/tree/parent、被测源字节和唯一允许的 red materialized diff 前后检查；不以 HEAD 冒称 red 的脏工作树是干净产品。

## 进程拥有者和失败保留

使用未改正文的已审 `owned.run_owned`：每个 Cargo/libtest/peer stage 是独立、平面的 owned process group。peer 的两个服务继承该 group，没有 nested setsid；TCP fixture 的 std::process::Command 同样未新建 group，其 Drop 回收直接服务。该套件不套用正常 builder 的多层 stage ownership 假设。

通用 owner 本来要求 exit 0。red libtest 的原始 exit 101 因此仍留下 `runner.complete=false`，不会被改成 0。调用者仅在 exact 101、无 timeout/interruption/signal、waited 且 group absent 后，将该通用 exit-zero 拒绝交给准确的 failed-test oracle 判断。negative 通过指“负控按计划触发”，不是产品通过。

SIGINT/SIGTERM、超时、编译/测试异常均进入已有 owned cleanup。只有实际 reaped 且各 captured group absent，才可读/散列/归档其完整输出。若任何启动或回收不确定，只打包顶层执行回执；不扫描或杀全局进程、不打包仍可能被写入的 ELF/log。正常失败保留 stdout/stderr、编译 JSON、实际命令、源码/ELF 身份、peer wire/进程记录和非零退出。没有自动重试，旧失败不会被覆盖。

## 远端入口

发布 helper 的 review branch 和精确 workflow 后由 Root 触发；此源码准备不执行以下命令：

```sh
python3 harness/tools/research/pr158_timeseries_native_r5_correctness_r1/run.py --repo source --harness harness --target build-target --output evidence-full-green --profile full-green
```

其余 profile 由冻结 workflow matrix 各自独立运行，`fail-fast=false`，不以某个 job 通过代替全部矩阵。每个输出目录必须新建；归档和失败元数据由 workflow 留存。最终独立审计需复核实际 source、fresh producers、ELF、全部 57/3/204 计数及回收，当前所有结果仍 pending。
