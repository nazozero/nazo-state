# V 独立裁决 · Draft #95 单帧 gather-write

**通过固定候选在既有 Linux 单路 WAL 合同下的增量正确性和架构审查。暂缓当前全模式实现的生产采用。** Write 的帧写入成本有独立于格式变化的优化空间。后续仅在 Write 追加路径启用的设计可保留统一核心，其实现、ELF、正确性及性能资格均待独立固定。本裁决仅涉及 #95；U 的性能与稳定性签署独立。

## 审查身份

| 对象 | 实际 Git 提交 | 干净检出的清单 | 成功 CI 及实际 checkout |
| --- | --- | ---: | --- |
| 生产参照 | `1be418ac11b1df90e8291968b74f0a56ea16e70f` | 183 | [46884201113](https://github.com/nazozero/nazo-state/actions/runs/46884201113)，push 检出该提交 |
| 运行时 | `e7a4721668e67b3221c5723d8b06272d0d1c7a23` | 186 | [46902057967](https://github.com/nazozero/nazo-state/actions/runs/46902057967)，push 检出该提交 |
| 证据 | `4ecec344c44268fb784ae46f7347eb86eba9dea7` | 216 | [46905210395](https://github.com/nazozero/nazo-state/actions/runs/46905210395)，push 检出该提交 |
| Draft PR | 同上 | Git tree 与证据头相同 | [46905455350](https://github.com/nazozero/nazo-state/actions/runs/46905455350)，检出临时合并对象 `2f4e59cc5d27b857f96b05c248f46b20ff89ab15` |

逐一核对了四个 job 的 checkout 日志、结论与冻结提交。三个独立干净检出均通过仓库的 `tools/source_manifest.py check`。PR 合并测试与证据头的 tree 同为 `30840bb71d418cd9b4235da0e3006afe2c62575f`。生产参照到运行时只有 `src/journal.rs` 含生产改动，另有测试、两个故障 shim、驱动及清单改动。运行时到证据头仅改研究资料与清单。三个版本的根 Cargo.lock 相同。运行时 journal SHA-256 为 `72a1a8bc1a7788aa5ee6aa960f656c51d1d147277f34536a85fdd44b48847496`，根锁文件 SHA-256 为 `9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02`。

## 写入与失败路径

1. 原 20 字节小端头仍含载荷长度、位反和原 CRC32；随后为同一份已编码载荷。每笔事务各占一帧，批内逐帧完成。头、两个 IoSlice 描述符均位于本次同步调用的栈上。payload 由提交批次或 checkpoint 编码缓冲持有，借用只持续至写入返回。循环移动描述符，不复制或重编码载荷。
2. 循环不变量是剩余向量恰等于原帧尚未写出的连续后缀。每次正返回只推进该字节数；可停在头内、头尾或载荷内。头全部写完且载荷为空时，标准库同时跳过尾部空切片。EINTR 保留原游标；尚有字节时零返回转 WriteZero；WouldBlock、ENOSPC、EIO 等其他错误原样上送。文件按普通 Write 合同返回，单次 writev 无须原子完成整帧。[冻结实现](https://github.com/nazozero/nazo-state/blob/e7a4721668e67b3221c5723d8b06272d0d1c7a23/src/journal.rs#L191) · [固定编译器的 advance_slices](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/library/core/src/io/io_slice.rs#L285)
3. 受控 Writer 分别枚举空载荷和七字节载荷首写正返回 1–20 与 1–27，含整帧完成。错误控制覆盖七字节载荷已写 0–26 字节时的四种失败，共 108 个组合。成功用例核对最终全部字节，错误用例核对错误种类、前缀长度和调用次数。实际 C shim 在已武装的目标 WAL inode 上截获 writev，只交出首个 iovec 给既有 write 故障点；其余描述符走真实 SYS_writev。故障注入、无注入 strace 与受控 Writer 是三类证据。20 项 Write、12 项 owned 多键、目录同步重试、26 项接入与 5 组服务控制沿用已有收据。
4. 影响的第二个调用点是 checkpoint 临时文件。原 shim 对它的 fsync 等边界已有覆盖，但对该文件直接透传 writev。本轮仅补下面一个控制；未重跑既有矩阵。
5. 本签署范围是 Linux。固定 Rust 标准库文档注明 Windows 的单个 IoSlice 超出 32 位长度可触发 panic。没有 Windows 大载荷或跨平台等价资格。[IoSlice::new](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/library/core/src/io/io_slice.rs#L215)

## 独立 checkpoint 反例控制

通过公开 WriteStore 写入并显式同步两个值。独立子进程的文件长度上限设为 31 字节，忽略 SIGXFSZ，使内核返回实际 errno。观察器将原有 iovec 原样交给 SYS_writev，记录返回值并保留 errno。checkpoint.tmp 的前 8 字节为 magic。内核对长度 [20,137] 的一次 writev 返回 23，实际越过头尾；下一次只收到 [134]，返回 EFBIG。临时文件长 31 字节，原活动 WAL 逐字节一致。原句柄的读、写、取得前缀、先前取得的前缀同步和再次 checkpoint 均失败。重开恢复两个已确认值，失败后尝试的新键缺失；随后成功写入、checkpoint、再重开并核验三键。此处是 Linux 系统调用与文件收据，不授予真实掉电资格。[V 控制源码](checkpoint_control.py) · [实际返回值与 ELF 收据](checkpoint-receipt.json)

复现使用 Linux、C 编译器、Python 3 与 Rust 1.100.0。运行 `python3 checkpoint_control.py /path/to/frozen-checkout`。脚本在临时目录编译控制程序，保留原 crate 和依赖锁，退出时释放目录。

## 发布、屏障与恢复

- Journal 在写批前置 poisoned；每笔帧遵循原始队列顺序。Write 完成本批 OS 写，Sync 还须完成本批 sync_data，随后 Committer 才可更新 completed、唤醒等待者。相关分片仍覆盖各自事务的提交与发布，调用成功后服务才可返回成功 ACK。Write 的 completed 描述已完成的 OS 写入，不标识稳定介质水位。
- 出错批次不推进 completed，待写队列清空，等待者被唤醒并见到失败。失败句柄封闭，已成功对外发布的操作保留其原语义。失败调用有可能已在文件中留下完整帧；既有写后 EIO 即观察到新值。重开时按完整帧处理，不承诺失败等于回滚磁盘。
- written_prefix 在同一锁下读 completed；票据绑定当前实例及其生命周期。显式 sync 独占 journal 执行真实同步，可以连同更晚的帧一同落盘。Checkpoint 仍全分片取像、写临时文件、同步、rename、同步目录后换活动 fd；票号不重置。恢复仍校验 magic、长度补码和完整帧 CRC，只截不完整尾帧。已有源/候选 WAL 双向开库通过。[提交器](https://github.com/nazozero/nazo-state/blob/e7a4721668e67b3221c5723d8b06272d0d1c7a23/src/commit.rs#L40) · [Journal 与恢复](https://github.com/nazozero/nazo-state/blob/e7a4721668e67b3221c5723d8b06272d0d1c7a23/src/journal.rs#L113)

## ELF 与采用边界

| 身份 | 基线 SHA-256 | 候选 SHA-256 |
| --- | --- | --- |
| 作者实测 reliability_probe，三台使用同一对 | `9522c2464da9f98d55bbbabbedfb67168946abcd4483fce6a958ae3efa0fee95` | `2a62dd0cc1b82ffa7627451dc29c5c4f30f0260a9abcfb3221ef1411d0372c0a` |
| V 在干净检出按原命令构建的 ELF | `3a7c488b070c22138f6852df6a2bd9617f8b4992f399236d65f8f0b8bd1f7b39` | `ab9119dd237368e9739cbec3d86a879c02b8f2fd73def04dcd18f92b0b18f752` |

逐行核对 344 条测量记录（Write 96、Sync 96、controls 104、replicate 48）、8 条独立 strace 和三台环境收据所列的 ELF SHA。作者从基线上有补丁的工作树编译候选，runtime 源文件摘要与提交相符。V 重建的两个 write_frame 符号长 539/564 字节；逐条指令助记符与作者归档的 158/151 条一致，并分别引用 write 与 writev。两份重建 ELF 的整体摘要不同。实测原 ELF 的核对范围是逐行收据、归档反汇编与源码身份，未取得原始二进制在本地重新散列。V 没有将重建 ELF 的性能归入作者数据。[原始证据与复现说明](https://github.com/nazozero/nazo-state/blob/4ecec344c44268fb784ae46f7347eb86eba9dea7/research/gather-write-22001/REPRODUCE.md)

Write 四格作者吞吐配对均 6/6 胜，最终屏障已计入；4 KiB 四调用者 P99.9 单轮仍有 1.264 倍。Sync 四格吞吐配对中位 0.958、0.998、0.951、0.989；64 B 单/四调用者 P99 为 1.120、1.084 倍。C 主机维护混合 Write CPU 为 1.293 倍，B 主机补测方向不同。Memory 的跨环境波动与 #92 既有不利结果保留。上述结果足以阻止将当前全模式实现直接用作生产默认；没有进行 U 的独立性能验收。[原始配对](https://github.com/nazozero/nazo-state/blob/4ecec344c44268fb784ae46f7347eb86eba9dea7/research/gather-write-22001/PAIRS.json)

仅限 Write 的最小边界在现有 append_batch_with_sync 的编译期策略处。同一份头构造和 CRC，同一队列、同步、发布、屏障、恢复及公开 API；仅选择写出头与载荷的方式。若目标限定为 Write 普通追加，可保留 Sync 追加及共享 checkpoint 的生产写法，避免让全分片维护无意继承 gather-write。新分支实现仍须固定源码与实际 ELF，核实 Write 命中新路径、Sync 及 checkpoint 命中预期路径，再签相应正确性和成本。本轮没有实现这一新候选。现有 G3 独占外部资源重建、可信时钟、全量有效状态驻留、真实掉电、设备故障、长期稳定性、竞品直接替代等既定限制全部保留。
