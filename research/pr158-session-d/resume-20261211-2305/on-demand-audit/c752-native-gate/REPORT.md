# c752 原始正确性证据独立审计

**结论：857 项检查通过，0 项 finding；原始 11 个具名正控和唯一 STOPPED 反事实失败均已核实。** 本报告记录已完成的隔离审计，不把 CI 状态本身当作证据，也不产生性能结论。

## 冻结身份与来源

- 共同父：`f7ca67585c30881278bb97f2153fb146707bac0a`。
- 实际候选：`c75287c813c0bd89055128c993192cf76de910c5`，tree `51d8cd635cafd775f97609b33b158a21bdb2473c`。
- 原产品正确性：[run 48827854234](https://github.com/nazozero/nazo-state/actions/runs/48827854234)，artifact `16548156600`，原 ZIP **121,956,212 B**，SHA-256 `bf18f0e8935b0bfa19b1223f16fc963e04b2e1848bbccfea9c5464bf914c2515`。
- 独立审计：[run 48836224319](https://github.com/nazozero/nazo-state/actions/runs/48836224319)，工具提交 `ae76b6e73cf28248b086f572e0ce979097645d37`，tree `0140be37bdca891c32513349f0ce8cde052daecb`。审计源码与原 producer 分离，未导入 producer validator。
- 独立重算实际时间：2026-12-11 **17:28:21.435744—17:28:22.635517 UTC**。隔离 runner 先下载并重哈希原 ZIP，再直接读取解包证据；由 native Git 读取候选源码，**567/567** 编译输入与原冻结 snapshot 一致。

## 实际重哈希的两个 ELF

| ELF | 字节数 | SHA-256 |
|---|---:|---|
| 正常保留 ELF | 335,483,608 | `41978beee6bfbf510007a7b4cee6872be1f97ae2d2d4cc0acb517f21753304cd` |
| 仅撤 STOPPED 检查的 ELF | 335,482,848 | `8d41054b034e2cc948bee057c6366c45d4c6755560ee3172bb39a6b084efc51a` |

原始 Cargo JSON、实际 rustc 命令和原始 libtest 输出共同确认 Rust/Cargo **1.100.0**、服务器完整命名 feature 闭包、**O3 / ThinLTO / debug 1 / CGU 1**。四个运行时库的真实命令为 O3、CGU 1、debug 1、`linker-plugin-lto`；不能误要求依赖库命令都出现最终链接器的 `lto=thin`。负控复用相同运行时库，只有目标测试 ELF 重建。

## 正控、负控与恢复的实际边界

11 个具名测试各实际运行一次并通过，包含资源默认未初始化、注册不启动、冷启动失败归还资源并重试、Config/Random 生命周期、真实 STOPPED 冷启动拒绝、真实 SAVE 失败恢复准入，以及原有 worker panic / failed dispatch 三项回归。原始事件观察同时核实 socket EOF、Permit 归还、busy 释放、source/Waiters 释放和 sender/completion 状态。

负控只删除 `shutdown.rs` 中 **98 字节**的 STOPPED 许可检查，保留同一个 active mutex、wrapper、Weak 升级及其他代码。原始 negative 运行退出 **101**，仅一个指定测试 FAILED，唯一 marker 为 `D_LUA_STOPPED_COLD_START_FENCE: a stopped runtime accepted its first dispatch`，实际 panic 位于 `resource_tests.rs:416:5`。随后原输入 hash、manifest 和干净 Git 状态恢复，再用原正常 ELF 跑完全部 11 个正控。

STOPPED 正控是“真实 claim → 真实 SHUTDOWN NOW 完成 → 首次真实 dispatch 拒绝”的确定次序；没有把并发相反次序或所有交错宣称为动态测试过。SAVE 失败正控通过真实 native save 的文件替换失败验证恢复准入和首个 Lua 请求成功，**不是持久化 Store 重开测试**。本门的 EOF/资源关闭断言不能替代公共持久化重开、崩溃或断电验证；公共共同 oracle 仍由后续各性能臂执行。

## 原始小收据与核验边界

原始文件位于 `independent-run48836224319/independent-on-demand-audit/`，均保留下载字节：

- `producer-receipt.json`：**34,600 B**，SHA-256 `feb44f2c01d0d6fb1949f7381dc7dc61c027fce853d14a07e6b9c33949b95fba`。
- `receipt.json`：**8,620 B**，SHA-256 `1959091c0b4ca6e78017b5ff1d072a9503cd043b1b1d472901f13b2bf507fd4f`；schema `pr158.independent-on-demand-resource-audit.v1`，绑定原 producer hash。
- 取回的独立审计 ZIP：**15,515 B**，SHA-256 `0b53e79e271f726e514392ae233bc86015c8ccceabdaceb242ad3ec5037a3a8c`；artifact `16552018143`。本机仅下载此小包并核对收据、原字节哈希、审计源码身份；**大 ZIP 与两 ELF 的重哈希发生在隔离 runner，本机未重新下载或执行它们**。

原包没有保留运行时 **rlib 本体**，因此只独立核实其原始 Cargo features/profile/path、真实编译参数及负控 fresh 复用；不把 producer 记录的 rlib SHA 当作已独立重哈希。原 e97 候选的实际 E0499 编译失败及零测试记录继续保留，不被 c752 的成功结果覆盖。
