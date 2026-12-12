# R4 的 D12 按需资源与首启用预筛查

**当前默认 HOLD，未通过执行资格。** 本目录基于已公开续接提交
`14271866608cc73d005b53294612c73168ba595d`，只准备消费该轮不可变 mixed producer。
没有 Cargo、rustc、产品重建或下载入口；原 R2、续接 helper 与产品保持原字节。

## 来源资格

| 对象 | 冻结身份 |
| --- | --- |
| P | `c7218b734c300c207c6f69959338aad2eb4e9fb3` / tree `080fec200f737e4b37a514b3742de488670668e4` |
| N R4 | `53d5476e0b152e5581ef0699f5bdbab9110ea0a7` / tree `079a200217ee08091da616d044044ceed0988419` |
| mixed producer | [run 48990330050](https://github.com/nazozero/nazo-state/actions/runs/48990330050)，实际新 artifact ID、receipt 与首轮 ordinary hash 等待真实结果和根审查；不猜填 |
| 原 P namespace | [失败 run 48983086294](https://github.com/nazozero/nazo-state/actions/runs/48983086294)，artifact `16621331433`；原三 ELF、268 reported link inputs 与缺 `CARGO_PKG_VERSION` 的失败记录保留 |
| 原方法 | `2738c1de0b52c206a9b7ccc928464f9f62fbaa47` 的 D 控制器与完整原协议 |
| 原 D driver | 七个 `7e98d1d499cf23cafb4a4dce5ac444403b744f27` Rust 输入，补链时显式采用实际 service metadata 的 package version |

`mixed_inputs.py` 是已公开同 job verifier 的迁移 reader。原 producer 的
source/out-dir、实际 argv、metadata、link-inputs、fresh 记录与 host probe 均保持原事实；
当前文件只按 `origin`/`new` namespace 相对 ref、bytes 与 SHA-256 定位，
不建立或伪造旧绝对目录。P server 来自 origin；两臂 D driver、P cache extras 与 N
来自 new。首次源码 Rust 1.100 O3、CGU1、ThinLTO、debug1 与 fresh 门继续核查。

reader 直接复用原 `Origin`、命令与 D-link 检查、N cache utility。P cache 仍核
实际同 runtime Embedded/TCP exact、原 flags、直接 rlib、ELF/server hash 与唯一输出，
只把 data env 与历史 producer root 比较，和当前读取文件的根分开。不会重执行
cache oracle，不把 O0 CI 当作 O3 门，也不把旧失败的 R2 receipt-v2 改名为成功来源。
旧 P 的完整 sysroot/CRT/linker 未留证；新的 link 事实与限制沿 mixed receipt 保留。

`qualification.py` 还要求根侧审阅首轮 ordinary 的实际 plan/result/owned execution
与机器资格 hash，并确认它们绑定同一 mixed receipt。ordinary 描述性完成或 AA HOLD
都不自动变成 D12 的统计资格或组合采用；D12 仍执行自己的完整 AA 门。
任何 missing artifact、未审阅结果、来源变化、未完成或未回收的旧进程证据均 HOLD。

两个 helper 的 `common`/`origin`/`verify` 用独立别名加载，临时全局别名和 `sys.path`
在 `finally` 恢复。producer 的 shard 数量只作历史观测，不要求未来 D12 宿主复制它；
D12 的同宿主、affinity、CPU 配额与首启/pulse 身份继续沿原方法另核。

## 12 项及固定计数

清单见 `frozen-study.json`：八项 steady、两项 cold、两项 activation。
先从原 54-case 计划完整生成，再过滤所选项。保留原 `cell`、case 顺序、
`block/rep/pair_index/order/role`，不能对 subset 重新编号或重新计算 first-role。

| 阶段 | 范围 | cell 数 |
| --- | --- | ---: |
| SMOKE | 每项 P/N 各一次，原完整验证与采样下限 | 24 |
| AA | 每项六 blocks；steady 六 pairs，cold/activation 各 24 pairs | 288 |
| AB | 与 AA 同一计划，peer 改为 N | 288 |

smoke 不贡献 AA 样本。全部 12 项 AA 的所有 primary gate，包含整体 median 和
双方 first-role strata，均满足原阈值后才允许任何 AB。AB 启动前重新读取 AA；
最终 AB 判读再次在同一次调用中重建 AA 与 AB。失败、超时、缺行、重复、时序
或来源不符均保留原文件并 HOLD，不重试、不替换窗口、不改变阈值。

## 复用边界

`original/` 十份文件逐字来自原 D 提交，`provenance.json` 记录 Git blob、字节数
与 SHA-256。`common.protocol()` 仍验证**原** 54-case 协议的 canonical hash；
其中旧 source/private-gate 字段仅作为历史方法来源，不作为当前来源资格。

`panel.py` 只改入口、来源身份、subset schedule 和元数据。原逐 cell 执行循环
保持相同 AST；`owned_server`、`execute`、`validate_result`、CPU/lifecycle、
首启、pulse、正常 reopen 和 `paired` 直接调用原函数。`cpu.py` 的三项 guest
topology 函数保持原文。

`audit.py` 复用原两个 streaming reader，明确适配新来源 envelope、12-item
inventory 和缺号 cell 文件路径。`ADAPTATION.patch` 列出这几个接合点。
原 metrics、分位数、AA bounds、双方 strata、全 CPU 账本与正常 reopen 校验未改。

执行仍用 R2 已审查的共享锁、pending-only 信号和 owned command 清理；每个
面板位于其独立进程组，子入口核父进程 incarnation、session/PG、stdout/stderr
inode、前置命令和实际持锁身份。原全局 16,200 秒、单 cell 180 秒、8 GiB
初始空闲磁盘约束保留。每次 audit 使用不同 derived 文件，原 raw/失败数据不覆写。

## 有限结论

本面板描述单 runtime 的未用 Lua、真正首次 EVAL、激活后 GET/EVAL 与固定负载
pulse；整个进程的 RSS/PSS/thread 观测不等于每个子资源都延迟构造。
当前 R4 的 `VmCatalog` 在普通 runtime 构造链上仍存在，不能由 lazy worker
推断“Lua 完全未用时没有任何 Lua 配置成本”。

Cold 无 P99 结论；pulse 固定 offered rate 不是吞吐提升；Write/Sync 验证的是
正常关闭与首次 reopen，不推导掉电/crash 保证。该 subset 不覆盖旧全部 54 格、
FUNCTION/FCALL 首启、Embedded Sync Lua、TCP Write 首启，也不能独立接受整个
typed/Task/affinity/F 组合。`performance_accepted` 始终为 false。

原 D `f7→c752` 最终通用性能 HOLD 仍见
[`89cdb8b3` 最终报告](https://github.com/nazozero/nazo-state/blob/89cdb8b3e4bedb28a28ee3a1248743f9eaa0838d/research/pr158-session-d/resume-20261211-2305/on-demand-study/FINAL-20261212.md)。
本目录不重跑、下载或复算那次 54-case/1728-cell 数据。

## 开门之前

根侧须先核实续接普通首筛的实际结果、填入外部 `review-template.json` 所需的
新 artifact 与 receipt、origin 身份、普通 plan/result/owned 和机器资格 hash。
实际 review 放在本目录之外。`execution_enabled` 目前仍为 false，未知新 artifact
ID 保持 null；根侧确认实际资格并重新冻结 helper/config 后才能启用。

本目录没有 workflow。入口为 `python -B run.py`，显式提供 `--payload`（下载后的
new 根，内含 build/measurements）、`--origin`（旧 P artifact 根）、review、全新
output/work 和资源锁。不重新取得、重建或链接任何一臂，也不改已公开续接输入。
