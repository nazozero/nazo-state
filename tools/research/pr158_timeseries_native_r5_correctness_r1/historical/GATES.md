# bbf 原生 TimeSeries 集成门禁

这份记录是正确性证据，不是性能验收，也不代表已采用候选。基底为 `bbf4bf8bc3e8bc0b1d346f44b79352cefddc9c68`（tree `de4ab6a5031ed2db29cc435f156e392ee252e0f1`）；只叠加已审的 16 路径原生 TimeSeries 集成，不包含 Activity、Native layout 或 Lua VM 优化。

## 结果

| 构建 | 实际测试 | 结果 |
| --- | ---: | --- |
| full，反向移除私有 native fence 生产修复 | 3 个真实 publication failure fixture | 3 项均在新增 `native entry` 断言处预期失败，退出各 101 |
| full，恢复同一生产修复，固定同一 oracle | 3 fence + 12 native/transport + 2 alignment + 1 transaction + 3 native TCP + 2 capability + 1 embedded | 24 项通过 |
| `--no-default-features --features timeseries` | 11 native/transport + 2 alignment + 1 transaction + 3 native TCP + 2 capability + 1 embedded | 20 项通过 |
| `--no-default-features --features lua`，没有 TimeSeries | 3 TCP capability/缺席入口 + 1 embedded across-store | 4 项通过 |
| full 真实双 peer，复用冻结 probe | AUTH、错误密码、SELECT、named remote ACL、精确时间戳、TTL、只读状态等 | 102 checks，零失败 |
| timeseries-only 真实双 peer，同一 probe | 同合同，Lua/Cluster 实际 inventory 均缺席 | 102 checks，零失败 |

合计 **48 个通过测试、3 个预期失败负例、204 个通过真实 peer checks**。每次 libtest 执行前均检查实际 `--list` 名称和非零精确数量。native TCP 的 3 个现有测试包括 RESP2/RESP3、DB0/DB7、embedded 结果对照、staged EXEC/expiry，以及 Write 和 Sync 的已 ACK open-bucket 状态重开；这是进程重开保证，不是新增断电故障证明。

## 身份证据

所有要求的构建均捕获 Cargo `fresh=false`、当前独立 worktree 的实际 rustc 命令、feature 集、实际 ELF magic/SHA256/字节数、源文件前后哈希、原始退出码与 stdout/stderr。O0 门禁使用 Rust 1.100.0、CGU256、debug0、LTO off、jobs1；没有把这些测试构建当作 normal 性能构建。

- 红 libtest：202415376 B，`dccfe0dd59fe387b893cc2c63171d25bc4c206785fc65403f85074a46c420571`。
- 绿 libtest：202421480 B，`705e799f383717c885049dc2783249818cb32aa68b70d97ab94c3564828fe6e7`。
- 红绿源文件差异经复核仅 `src/timeseries_cluster/native.rs`；共同 fence oracle 字节一致。见 `fence-red-green-identity.json`。
- 11 个最终绿色 ELF 已保存在 `retained-elf/`，跨 feature 构建后重新验证哈希不变。
- 44 个本任务拥有的 process groups 已在最终检查中确认全部消失，真实 peer 的 4 个 owned server 全部回收。

full TCP 首次构建发生过 ENOSPC，退出 101。保留了完整失败日志、临时输出清理清单与重试记录；释放空间后仅重试未完成的 TCP 阶段，未重跑已通过的 18 个 full lib 测试。按各次 compiler-artifact 清单回收不再需要的 rlib/rmeta，未删除最终 ELF、源代码或原始证据。

## 最终源交付

`native-on-bbf-final.patch`：**107544 B**，SHA256 `5020316bc6eb82bc2b5879bcb93c67f0f18a9dbc1cd69ba5d4d9c81044e45bcc`。

`final-source-pins.json` 包含 16 文件的 base/new Git blob、SHA256、字节数、受保护最新修复、全部 gate receipt pin 和保留 ELF 路径。实际 rustfmt 仅改变新增扩展的 `fence_tests.rs` 格式；`git diff --check` 通过。源工作树现交还 parent，parent 将单独刷新 manifest 并创建研究用精确 commit；本记录的已测 Rust 文件不会因此被静默替换。

新 fence oracle 动态证明已有 publication fence 的直接/EXEC 拒绝；没有独立注入扫描中才出现的新 fence。后置 availability 检查不能被描述成已完成该 interleaving 的动态证明。legacy fallback 的 >2^53/LATEST 限制保留在前一份 `AUDIT.md`，未因当前 native 门禁通过而抹去。

下一步是以 bbf common 和这份集成候选构建正常 O3/CGU1/ThinLTO 配对产物，并完成默认多 reactor 与普通控制复测。这里没有替代该步骤。
