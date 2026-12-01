# V77 正确性检查点

唯一被测对象是 Draft PR #76 的 `ce9613752e4dcde5eaca050302e612e53300a7e2`。独立检出和 F 的 15 项构建输入匹配，独立复核全部 130 个清单文件及 Git blob。三份真实服务 ELF 的可执行 PT_LOAD 长度 424,416 字节、SHA-256 均为 `c6a92288d84e738abf522ddd8fce141dd39b5cb1a04b000ceaf377bd3e6c1b5a`。其完整文件散列分别记录，不能互换各自的历史收据。[构建身份](identity/verified.json) · [源码谱系](identity/lineage-blobs.json)

| 范围 | 独立结果 |
|---|---|
| 原生内存 | 已声明 API 正确性通过。原生依赖图、55 项测试、5 个借用逃逸编译负控和 23,669 组动态读取均已复核。 |
| 通用原生 Sync | 拒绝通用发布。独占资源值插入并确认，只修改 TTL 再确认，正常退出后恢复器会在前一实例仍存活时再次执行 Deserialize，并返回 InvalidData。两帧 CRC 均正确。checkpoint 位置正负控制见持久化报告。 |
| 已进入的持久写操作 | 另一线程已确认持久故障时，正在等待的 update/transaction 仍可执行一次用户回调，再返回 Err。测试中 WAL 字节及重开状态正确。需要在回调内发出外部业务动作的调用方必须考虑该窗口。 |
| 限定字节服务 | Linux 回环单库、文档命令子集通过本轮行为门。三种 GETEX/SET 选项边界保留原始差分，纯字节服务不触发独占对象重建问题。 |
| 性能 | F 原始 8 个原生进程、32 个线协议窗口已逐行复算。每格两次且无延迟样本。U 的正式数据按独立进程、同轮配对与角色人数另行归档。 |

[原生回归](native/REPORT.md) · [WAL、checkpoint、错误与重开](durability/REPORT.md) · [服务和竞品语义差分](service/REPORT.md) · [工作区命令](gates/commands.txt) · [F 冒烟复算](performance/f_smoke.json)

研究分支只保存收据、驱动和说明。审计工作流从固定的候选 SHA 构建。目录同步错误注入与进程 SIGKILL 有各自收据，目标存储设备的物理掉电资格需单独验证。
