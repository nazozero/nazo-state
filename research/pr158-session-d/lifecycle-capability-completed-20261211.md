# D · FCALL 宿主生命周期与纯 eager Lua 能力闭包

本次从两轮中断后的真实断点收取最终产物，未重复旧性能面板。最终正确性与成本判断分别记录。

## FCALL 宿主详情释放

生产提交 `2c9fce10fab9b58639c53729483a731b8a9a3239`，修订测试/工具头 `20e61073eadb9ff165da3f4ca4737c1ad8808634`。生产只增加 `script.rs` 的 21 行：函数执行结束、原 phase swap 之后，取走持久 Library VM 上的宿主 command/name/admission；先释放 detail mutex 再析构这些拥有者。Lua VM、upvalue、原生存储、原 phase 次序、错误前写入与 WAL 次序不变；EVAL 没有新增结束锁。STATS 获得 details 锁后再检查 phase，避免序列化已退役的详情。

修订专项 [48784579557](https://github.com/nazozero/nazo-state/actions/runs/48784579557) 的独立收据为 **381 checks / 0 errors**。两库 VM 一直被强持有并保持缓存；RESP2/3 的二进制 upvalue 及宿主命令所有权分别检查。5 个 exact 正例每次实跑 1 passed / 127 filtered，另两次独立生产回退先成功编译，再在预定不变断言失败：

| 回退 | 实际失败 | 结论范围 |
|---|---|---|
| 保留已完成 details | running_tests.rs:113，`finished-fcall-retained-host-owners` | 宿主 command/name/admission 未释放 |
| 省略 STATS 锁后 phase 复查 | running_tests.rs:259，`finished-stats-serialized-retired-command` | 本地锁合同会序列化退役命令，不冒称公开 socket 调度复现 |

正例还实际覆盖 BUSY/WATCH/KILL、bounded redo 的后续修改、Lua propagation flag 不抑制 Native WAL 恢复。两个回退各 exit101，0 passed / 1 failed，均非编译错误或超时。每次反向恢复及最终源码 hash 一致。原头 `fa9ce4de` 的相同专项成功、普通 CI 因 `.chunks_exact(2)` lint 失败与其 release 成功全部保留；修订只变测试 helper，未抹掉原失败。

最终普通 [CI 48784579393](https://github.com/nazozero/nazo-state/actions/runs/48784579393) 原始日志已独立读取：correctness、release-correctness 实际成功；optimized-correctness、native-service 是 skipped。两个新增具名测试在 workspace/all-features 中实跑通过；140 份 libtest summary 各自 0 failed，目标、feature 与重复配置分别保留，未相加为唯一测试覆盖数。

release 原日志包含默认 ThinLTO 服务构建、27 个 Linux admission 控制、13 个 grouped WAL/publication 观察、21 个具名 Native Write 故障 case、5 个 service contract、directory-sync 及 12 个 bounded put/delete 观察。Native 故障测试 ELF 仍是 unoptimized/debuginfo，不能称 ThinLTO 测试；也不是物理断电证明。

**采用边界：**所有权与 STATS 正确性已有实际证据，可作为独立正确性候选交 A。增加的 FCALL 结束 mutex 有真实成本可能；没有用释放容量断言冒充 RSS 或吞吐改善。后续完整功能 hot panel 与多 Library 大 ARGV 的 idle RSS/PSS 是新前瞻研究，不覆盖或重测上述正确性结论。

## 纯 eager Lua 能力最终门与覆盖缺口

能力头 `0600b8fa7a453209440ccb3cb81d29367f6ed098` 严格基于最小 eager worker `1267f682`。原专项 [48784543866](https://github.com/nazozero/nazo-state/actions/runs/48784543866) 的 artifact16522464036 为 2,902,540B，SHA256 `dfbf3ae3eba1ce7df8a2e563387f6f03ac8212117f6a26c16d00279c46edb394`；独立 **2,702 checks / 0 errors**。

- no-Lua 12 exact + all-features 16 exact，28 次实际调用、17 个不同名字；每次对应具名 1 passed / 0 failed / 0 ignored，filtered 与实际 ELF listing 分开记录。
- no-Lua ordinary library、binary、选定测试的 Clippy `-D warnings` 实际通过；九个 Lua package 同时不在 normal tree 与实际 compiler artifacts 中。
- 两格为 O0/debug1/LTO-off/CGU128，不是性能或 ThinLTO 证明。默认功能的普通 [CI 48784543688](https://github.com/nazozero/nazo-state/actions/runs/48784543688) correctness/release 成功；另两 job skipped。141 份 libtest summary 分别保留。
- work/work_tests/admission 与 eager 父逐字相同，reactor 只有四处 Lua cfg；旧 lazy completion/worker 提交不是此树祖先。A 的 EngineSource/View、中性 RDB 与新 JSON/Search 接合仍由 A 组合验证。

原首轮 no-Lua Clippy 因 Args import 失败，关闭态测试 0 次执行；full 的 16 次执行成功另记。修订不降 `-D warnings`，原 ZIP/日志保留。

独立源码审查发现原 `embedded.rs` 把 memory_tests、search_tests、patch_tests 整个混合模块 gate(lua)。这些模块还含普通 LFU/EXEC/PURGE、FT.ADD/NOADD、Write/Sync reopen、list bounded redo/TTL/no-evict；旧 no-Lua ELF 确实丢掉三个名字。这是覆盖缺口，没有宣称对应生产功能已经失败。

已将最小纯测试修订 **`7b2534e44cba3b7f77e315ebd22b8bdb3112cef5`** 和工具修订 **`d567519f7defc548a15f54d1ed302cc69a675e8c`** 推原 D eager 分支。三个模块恢复 cfg(test)，只 gate Lua 专属片段；full 所有原命令与断言保留。no-Lua 通过明确普通命令/EXEC fixture 建立后续共用观察状态，不能称执行了 Lua。专项 [48789452506](https://github.com/nazozero/nazo-state/actions/runs/48789452506) 只补三名×两配置共六次 exact，普通 CI48789452465 另记；本文冻结时仍在运行，不提前记通过。

原两格 `generated_sources` 都是空对象：旧 glob 未匹配 Cargo 的实际 out_dir。原编译/feature/运行日志仍有效，不能声称旧包保存了生成目录源码。新工具从实际 `build-script-executed.out_dir` 留存 command_metadata.rs、command_catalog.json、command_documentation.json，缺文件/错误路径会失败；旧空记录不改写。

## 原始资料与继续位置

`evidence/lifecycle-capability-20261211.tar.xz` 是 3,463,620B，SHA256 `bfd6e46e65f9b893fd2d25582ecdedf0bc1c29deef9b1cd972b4c25ef98dc5d2`。52 个成员含内部索引；其余 51 个成员共 8,405,287 原字节，逐个 bytes/SHA256 已复核。包含两个版本的实际 gate ZIP、原失败日志、最终 CI 原日志、源文件快照与独立收据。ZIP 容器原字节未改变；没有上传或本地重哈希测量 ELF。

暖 COMMAND 目录研究 `adb4e31a` / 48789396037 已实际启动，保持冻结 metadata 两端；先96格AA全部过门才开96格AB。新 EVALSHA 最小候选从已验证生命周期树分出，复用已命中规范身份以省去全源码重复 SHA1，独立共同 oracle/生产提交，真实验证未完成；不能借用此处生命周期结果声称通过。

所有研究继续使用 D 专项分支与独立目录。无本地产品构建/benchmark，无新 PR，无 main 合并。后续结果应追加精确 run/source/actual features，不能将本文的旧 source 通过结论外推给新组合。
