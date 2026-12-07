# 长键所有权、批读与 WAL 恢复

生产基线为 `69eaf5bf`。Linux x86-64，AMD EPYC 9V74，Rust 1.100.0，仓库 release 配置。WAL 与 Checkpoint 测量使用 ext4。每窗启动独立进程，配对时交替或打乱运行顺序。

[results.csv](results.csv) 记录两臂各自的中位数、逐轮候选除以基线的比值中位数及方向计数。八键读取按整批计一次，TCP 报告命令吞吐和管线批次 P99。重开时间覆盖 open 至成功返回，返回后逐键校验。峰值是新进程的 VmHWM。

## 复现

在基线与采用版本的两个独立检出中，把本目录的三个 Rust 消费者放进各自的 examples 目录。分别构建，使用不同 target 目录，固定同一核交替运行两臂。下列命令在新建临时目录中生成测量数据。

```sh
work=$(mktemp -d)
cargo build --release --locked --example memory
cargo build --release --locked --features persistence --example write --example reopen
target/release/examples/memory same-long 4000
target/release/examples/memory batch 350000
target/release/examples/reopen "$work/db" legacy make 64000 8 16
target/release/examples/reopen "$work/db" legacy read 64000 8 16
target/release/examples/write "$work/wal" write test 8192 256 2
```

每个重开布局使用独立目录，两臂读取同一数据。将 legacy 换为 extent 可测试分道格式。其余重开布局为 10000×96 B 键×512 B 值和 48×8 B 键×64 KiB 值。Write 的独立复验另用 1536×4096 B×3 轮及 16×524288 B×20 轮，每轮回读后清理该轮目录。内存消费者文件头列出其他参数。类型化字段投影和 Checkpoint 写者复用既有[批读消费者](../full-path-after-137/continuation/embedded/probe.rs)和[并发写者消费者](../type-aware-costs/overlap.rs)，在两臂使用同一份代码。类型化消费者每窗操作数取 32000 与 256000 除以批宽的较大值。

## 采用边界

长键覆盖消除了输入缓冲可直接容纳目标键时的整值复制。无尾空间的完整循环出现局部退步。百万键上的八键快照受益，单键读取的首轮不利结果在双基线复验中没有稳定重复。两核饱和读写的结果随键与分片分布变化，未获得锁公平性结论。

普通 WAL Write 大帧合并头部与载荷的系统调用。256 B 的两批配对方向相同，4 KiB 与 512 KiB 的跨批结果有波动。未改变逐笔 Sync 协议或 Checkpoint 的全局切点。恢复在 open 私有表内按顺序应用大帧操作，最后检查 I/O、CRC、编码和期限错误后返回句柄。大量不同小键的坏 CRC 测试比基线多用约 1.6 ms 才拒绝文件。

同步确认、恢复隔离和媒体兼容经定向故障、进程中止及双版本读写验证。十进制解析、TCP 短头分支、紧凑参数索引和删除紧凑表历史字段均未纳入产品。有关竞品和旧版的合同与数值沿用 [#138 的采用记录](../full-path-after-137/ADOPTION.md)。
