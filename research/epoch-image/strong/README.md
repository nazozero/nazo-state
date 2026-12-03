# 同一 Write / Sync 合同的连续帧实验

**裁决：保留现行通用提交器，连续帧不晋级。** 对四写者、4 KiB、Write，连续帧相对移植到同一基线的 #95，三个同种子配对的吞吐为 0.650、0.627、0.742 倍，CPU/op 为 1.529、1.408、1.274 倍。这个结果足以拒绝把连续帧设为默认优化。单写者、64 B、Write 相对生产的吞吐为 1.416、1.516、1.101 倍，CPU/op 为 0.529、0.732、0.721 倍。

生产源码是 `f02191bd7e0bc0395b4c1701b1fb4c6f7b8408c0`，与 #101 交接提交 `fcc0a5d88127b52ea9c2c1d37ec2986c99f9a570` 使用相同运行时。三个引擎各自完整编译，公共驱动是仓库原有 `examples/reliability_probe.rs`。

| 实现 | 事务数据的准备与提交 |
|---|---|
| `base` | 原实现。调用者编码 payload。journal 计算 CRC、写 20 B 头、写 payload。 |
| `gather` | 将 #95 `e7a47216` 的 `write_frame` 原样移植至同一生产源码。在 journal 内通过 `write_vectored` 写头及 payload。 |
| `strong` | 预留 20 B 头，将 Postcard 直接编码进同一个 Vec，调用者计算 CRC 并填头，journal 对完整帧调用 `write_all`。每次内存扩容仍可重新分配。 |

现存的第二个对照是 #87 的显式已知字节类型编码。它在原生 DurableStore 上测过直接 `serialize_bytes`、四写者 4 KiB 时 CPU/op 的配对中位为逐元素的 0.797 倍，吞吐为 1.056 倍（4/6 轮提高）。小对象和单写者的反例见 [#87 的冻结证据](https://github.com/nazozero/nazo-state/issues/87#issuecomment-7331287352)。#100 优化恢复，#101 的 ByteCodec 用于显式保存。本面板固定普通原生 Vec 值，同时比较两种能够保留通用 Serde 合同的写帧改法。这里的默认采用反例来自直接同轮优于候选的 #95 对照，未尝试对上述历史专用编码或整个市场作排名。

三个实现均沿用单文件、事务顺序、错误后关闭、逐事务帧 CRC、正常恢复、checkpoint 和现有自然合批规则。WAL 的格式和每帧字节数相同。这项实验可以用于单独评估强合同热路径，无法给新的后台保存合同提供保证。

## 可复查结果

- `rows.jsonl` 和 `absolute.md` 收录 144 个进程。三臂、三轮交错、1/4 个写者、64 B/4 KiB，吞吐和延迟分进程计。环境为单机 x86_64 Linux、ext4、CPU 5–8。系统负载和设备排队可波动，三轮结果只支持工程筛选。每个进程重新建库，预填 1,024 键，结束后校验整库所有键值。Write 每进程计 16,384 次写并计入末端实际屏障，Sync 每进程 1,024 次。P99.9 样本尤其有限。RSS/PSS 为窗口末端，非峰值。重开时间包含完整值核验。`identity.json` 保存运行时代码、ELF、编译器等身份。
- 四写者、4 KiB、Sync 相对生产的三个配对吞吐为 0.906、1.241、1.800 倍，P99.9 比为 0.321、0.790、1.477。相对 #95 的吞吐为 1.000、0.895、0.785 倍。未得到普遍改进。
- 六个单写者实 inode 诊断均含 1,088 帧。生产为 2,176 次数据 write，#95 为 1,088 次 writev，连续帧为 1,088 次数据 write。三者包含另一次初始化文件头的 write。Write 有两次 fdatasync，Sync 为 1,088 次。`syscalls.json` 使用限制于目标 inode 的预加载包装，转发至真实系统调用。
- 附加单写者 Write 分配控制各 1,024 操作。64 B 下生产／#95／连续帧为 7.007／7.007／6.007 个分配或扩容/操作，对应 408.3／408.3／460.3 B。4 KiB 下为 13.007／13.007／11.007 个与 20,568／20,568／14,412 B。计数含驱动和维护。分配减少不足以推断总体 CPU 的变化原因。
- `tests.log` 为完整 workspace/all-features 测试，130 项通过、7 项标记忽略。`write-faults.json` 另行启动真实 Linux 注入工作进程完成 19 项、`owned-faults.json` 完成 12 项、`service.json` 完成 5 项。故障夹具按帧头及 payload 的实际位置识别目标，保留短写、中断、零写、ENOSPC、EIO、同步后回报错误和 SIGKILL 等断言。进程中止保留 OS 页缓存。
- `compat.json` 的八组实验覆盖备份/写入的旧新引擎、Write/Sync 的两种顺序，含 checkpoint、动态多键覆盖、一次静态依赖事务、多键删除、显式屏障。两种引擎分别用通用及字节流式解码器共核对 32 次。八个实际文件均为 20,991 B，SHA-256 均为 `e139b9f5dff7a7bc6123473c8325279cf7d32aa0f81c3fe50ea030c43d7c5910`。

## 复现

1. 分别建立三份同一生产基线，`base` 直接构建，第二份 `git apply gather-control.patch`，第三份 `git apply contiguous-frame.patch`。两个补丁都相对于生产源码。连续帧补丁还随附与单帧合并写相匹配的测试注入器。
2. 每份运行 `cargo +1.100.0 rustc --release --example reliability_probe --locked --features persistence -- --cfg write_candidate`。保存各自的 `target/release/examples/reliability_probe`，按本机实际 CPU 和目录运行下列命令。

```sh
taskset -c 5-8 python3 panel.py --arm base=/path/to/base-probe --arm gather=/path/to/gather-probe --arm strong=/path/to/strong-probe --tmpdir /path/to/ext4 --output results.jsonl
python3 analyze.py results.jsonl
python3 syscalls.py base=/path/to/base-probe gather=/path/to/gather-probe strong=/path/to/strong-probe
```

3. 连续帧树运行 `cargo +1.100.0 test --workspace --all-features --locked`。沿用仓库 CI 中的 `check_write_contract.py`、`check_owned_many_faults.py` 和服务 `tests/linux/write_contract.py`，将对应的构建产物路径传给原驱动。
4. 将 `compat.rs` 复制到两份源码的 `examples/contiguous_compat.rs`，分别运行 `cargo +1.100.0 build --example contiguous_compat --locked --features fixed-clock`。运行 `python3 compat.py /path/to/base-compat /path/to/strong-compat`。
