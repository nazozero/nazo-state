# Activity 下一帧边界：c776 两叶最小反证门禁

## 当前状态

本包只准备了源码、实际 Git 私有树、格式化和补丁接合证据。没有运行 Cargo、libtest、服务或 CI；没有更新任何 Git ref。不得把源码推演或历史六项通过记录写成当前两叶的红绿结果。

两叶均从 c776ac89d4a645539c3fa47358a83733aeb9d73c（tree a3f328bb3c94eb1d1337841874361bf4d675f60d）产生。`plan.json` 给出完整树与逐文件 byte/SHA256/Git blob：common 仅添加共同 test-only hook 和测试；retention 在同一共同测试之上加入历史 Activity 延续生产改动。没有第三种原子协议候选。

| 叶 | 实际私有树 | 正例 | 目标负例 |
|---|---|---:|---:|
| common | 4d7e8698c117b78446fc056df0b53f5406e71756 | 旧 7 + 新 2 | 0 |
| retention | 89116c0de9fa2d7eaa199a72186ec73aa3b4c7f8 | 旧 7 | 新 2，分别要求真实 exit 101 |

这是完整功能 O0/CGU256/debug0/LTO off 正确性检查，Rust 1.100.0。不是 normal O3 性能实验。共 18 次精确测试执行，预期 16 正例和 2 目标负例。

## 所要反证的边界

历史候选把前一条已完成命令的 Activity 存入 pending_activity，在下一轮以 take() 移到 previous。移动不等于析构；executing=true 因而跨过下一帧解析、RESP3 规范化和 ACL 授权。即使每条命令重新 admission，PAUSE 控制者仍可能等待已经结束的前一命令，直到后续解析结束。

两条新 oracle 分别让 transition 在下一帧边界之前发布、或在已进入该边界之后才发布。后者排除“解析前看一次 transition”便能解决问题的推论。每条 oracle 都执行 ALL/WRITE × 完整 RESP 命令/48 KiB 未闭合 inline 帧四个子例。

parser hook 仅控制调度。控制者在真实 await_activities 的等待分支调用 test-only observer，且仅在 parser_entered 为真后重新读实际 executing 状态，避免把更早的一次扫描误算为当前等待。显式 unpark 只要求真实控制者重新扫描，不改变任何产品状态，也不伪造线程归属或 PAUSE 回复。

观察到 Waiting 时先继续执行：退出 parser、按现有 admission 阻塞第二条写入、读取真实 PAUSE +OK、核验旧值、UNPAUSE、读取后续 +OK、核验最终值；每个控制线程 join，两个 Peer 在作用域末尾析构，之后才输出子例记录。全部四例收口后，目标断言要求四个结果都是 Acknowledged。

retention 的成功负控必须同时满足：唯一精确测试失败；真实退出码 101；四个子例均 WaitingForPreviousActivity；四例回复、状态、join 和 Peer 析构记录完整；唯一 panic 来自该测试的目标断言“PAUSE still awaited previous Activity at next-frame parse”；owned group 已退出、waited、quiescent，无 timeout、信号或 interruption。watchdog 超时、编译错误、其他断言、线程 panic 或不完整回收均失败，绝不当成有效负控。

## 发布与执行

将本目录 `kit/` 的全部正文发布至 helper 的 `tools/research/pr158_activity_parser_boundary_r1/`，并逐字复制同名 workflow 至 `.github/workflows/pr158-activity-parser-boundary-r1.yml`。只有 root 发布研究分支；本包未发布。

workflow 各 job 独立 checkout c776，common 应用共同 patch；retention 再应用 retention-only patch。实际源码仍记录 base HEAD，材料化叶树由私有 index 独立重算并严格匹配上述树，不能冒称叶存在一个未创建的提交 SHA。两个 job 的缓存键分开，构建前强制清理全部 workspace producer，要求实际 Cargo fresh=false 和唯一真实 rustc 命令。

在已正确布置 helper/source 的环境，入口分别为：

```sh
python3 harness/tools/research/pr158_activity_parser_boundary_r1/run.py --repo source --harness harness --target build-target --output evidence-common --leaf common
python3 harness/tools/research/pr158_activity_parser_boundary_r1/run.py --repo source --harness harness --target build-target --output evidence-retention --leaf retention
```

这两条入口用于两个独立 source checkout；不在同一已修改 checkout 顺序叠加。工作流已做到各 job 独立 checkout。依赖先按原锁文件 fetch；测试与构建使用 --offline --locked。

`owned.py` 与已审 R6 correctness helper 逐字相同；flat process group 在 spawn 前记 spawn_attempted，spawn 后立即绑定 PGID，保留所有退出/超时/信号状态并在 finally 收回。libtest 内控制线程使用 std::thread::scope 和显式 join，不产生新 session。每个 libtest 先实际 --list 防零测试，随后 --exact 单独执行；成功构建的 ELF 正文先保留再运行测试，前后 SHA 检查。失败原日志、源 diff、真实产物和 owner 回执一并归档；非 quiescent 时仅归档顶层回执，不把仍变化文件当成冻结证据。

## 证明范围

若实际结果满足门禁，只能确认历史 retention 将 Activity 生命周期错误延长至后续帧工作的具体边界，并确认所选七条既有 admission 语义没有退化；不能证明所有路径正确，也不能推算 PAUSE 延迟的量级或性能改善。没有测量或采用新性能候选。Release + SC fence 讨论留在旧研究笔记，未进入两叶、CI 或性能计划。
