# Completion 性能原件的源码与生命周期独立审计

**结论：7282 项检查通过，0 项 failure；六个保留 ELF 的原字节、四个真实公共 exact、AA/AB 全部 driver/server 命令身份与受声明覆盖的正常恢复已核实。** 此页不重复数值性能分析，不产生采用结论。

## 身份与实际审计位置

- 原性能 [run 48813408572](https://github.com/nazozero/nazo-state/actions/runs/48813408572)，artifact `16546492237`，原研究源码 `9a43a86c39b691f3a05aa5b045ea42990ca7da20`。原 ZIP **145,248,349 B**，SHA-256 `c787f2c6f8242def7c989f707ffb0065a8bcb6cc46b0a98612cc95a8d285c59c`。
- 被测父 `e87a0011000a51d958f6ed5e1c817c24e2a9faba`，tree `cfcf69bb1b6d30200ec33f9b8e11e880e1bd67bf`；候选 `d5d228eece661e71526b4154a62ac390d3458260`，tree `158a4ff5f953822dd5df6d0c9a37b31086a3e5fc`。真实产品变更仍只有 reactor.rs 的 +10/-1，另有 source manifest 更新。
- 独立 [run 48837758987](https://github.com/nazozero/nazo-state/actions/runs/48837758987)，审计工具 `86f8a3e51d7529a281a29c55e40c126b8b061ab1`，tree `e60c5bfad8ef975ce680036839cc1465056b1e57`。只用 Python 与 native Git，不导入 producer validator，不重编或执行产品。
- 实际审计时钟：`2026-12-11T17:36:53.822258+00:00` 至 `2026-12-11T17:36:56.686574+00:00`。原 ZIP、六 ELF 和全部 raw rows 的核查发生在隔离 runner；本机仅取回 **9,595 B** 原审计结果包并核验其哈希/源码身份。

## 六个实际保留 ELF

| 角色 / 程序 | 字节数 | SHA-256 |
|---|---:|---|
| parent / server | 75,775,432 | `1f319e0ff74e75a46bebf4a52dead50ecb00b819dc65da01d5ef03ae47d6e78c` |
| parent / driver | 67,250,328 | `5f650d7092b4d66d8e164af6f81933f5b0218169de72b5b675452ee806662100` |
| parent / startup | 66,852,944 | `34e6676c28b7aaf77c20397d5245fdc7ae8b98d77fb069607f806dc80d155dfb` |
| candidate / server | 75,775,688 | `ba3f689e5c22ff48e1309b4ccf227011f12bcdd2669a38d52abdefe07a71d094` |
| candidate / driver | 67,250,200 | `635191c85982efe30f6a22df86a902275cf51550d35b20af432347e537220049` |
| candidate / startup | 66,852,816 | `4a9171ded8e1b24328c58c196321efff17fdb76dc2caf4eff4fa5e686df74c37` |

## 实际编译、命令身份与恢复范围

原始 Cargo JSON、rustc wrapper 原始命令与链接命令共同核实 **O3 / LTO off / debug 0 / CGU 128**；旧冻结源码的完整 feature 闭包已核实，不能套用当前 A 分支的 feature 名称。全部 16 个 common 文件逐个与原研究 head 的 native Git 内容或其三项 AST 字面常量相同。父、候选各运行两个原公共 exact，总共四次具名成功；两入口的共同公共源码 hash 也已重新核对。
AA 与 AB 各有 360 个 main 和 72 个 concurrent 原始 cell。**AA 两个角色的实际 driver 命令、TCP server 命令和 metadata 全都指向同一个 e87 parent 的对应二进制**；不是只核 server。AB 则分别绑定冻结的父/候选身份。因而 AA 顺序分层差异不能归因于两臂使用不同 driver ELF；该观察不改变原先的性能门或后验分析性质。

| 原始记录范围 | AA | AB |
|---|---:|---:|
| main driver 命令身份 | 360 | 360 |
| main TCP server 命令身份 | 180 | 180 |
| main Embedded Write/Sync 正常重开 | 120 | 120 |
| main TCP Write/Sync 明确没有重开 | 120 | 120 |
| concurrent 原 owned server 正常关闭、EOF、exit 0 | 72 | 72 |
| concurrent Write/Sync 实际 GET 字节恢复 + reopened server 正常关闭 | 48 | 48 |

公共 TCP exact 含 recovered FCALL；公共 Embedded exact 核 recovered data，未在重开后再调用 FCALL。Main TCP 原始 rows 不保留 owned-server close journal，不能把 driver/runner exit 0 改写成独立观察的 server EOF/exit 0。正常关闭后的确认写入恢复不覆盖崩溃或断电；原耐久存储目录没有归档。

本包没有公共 oracle ELF 或运行时 rlib 本体，故其记录 SHA 不等于已独立重哈希；只有上述六个实际保留 ELF 完成了本体核验。性能原件也没有内部 pending-count instrumentation，不能单凭此包声称观察到 pending > 1。相关独立 owner 正确性证据须另列。

## 小原件位置与互绑

- 原审计 `receipt.json`：**11,977 B**，SHA-256 `548587e369c2f48ef28bdf951efd34523d20dd44d94fbe191b2b84ad0d4e3fa1`；目录 `independent-run48837758987/independent-completion-audit/`。
- 原小 ZIP：SHA-256 `9e1960b3ca1718946b0c7659beff9c26f8521a5e8d0f22cab417b7b807d21fd3`，artifact `16551613869`。
- 本机原字节复核：`independent-run48837758987-local-receipt.json`。源代码审计专门 job success；其他 ordinary CI 的队列或取消状态不属于本页通过结论。

## 保留的读者适配记录

最初的本机 metadata reader 对四个 actual exact argv 的判断过严，遗漏冻结调用中真实存在的 `--nocapture --color never`，因此原 131 项检查收据含四个 invocation findings。该原件保留为 `metadata-initial-receipt.json`；当时的 reader 源码没有另存快照，当前 `audit_meta.py` 是已适配版本，不能冒充初始源码。修正只使独立读者按原实际命令核对，未改产品、测试、原产物或通过标准；这不是产品测试失败。最终131项轻量复算及隔离7282项完整源审均无finding。
