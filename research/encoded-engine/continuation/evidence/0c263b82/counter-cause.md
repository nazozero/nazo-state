# 小键条件更新的单因素反例

冻结树 cf3dc2f5aebccfaf4fc9d3841f9d888a5c5d6603 的 Memory INCR 走服务器 counter、ByteStore::update、Table::update。当旧值位于紧凑表，旧回调结束后，写回过程会再次检查存储类别、紧凑宽度和期限。b100 的八种类型化回调将这些操作放在各自银行内。删除八重实例减少代码驻留，同时让部分原子更新变慢。历史 #132 已经试过单次十进制格式化和延后写回复，本实验沿用冻结版服务命令及协议，以便单独检验物理写回。

研究补丁仅修改 Table::update。找到活的紧凑行后，保留其值长度和期限；回调返回同长度同期限的 Put 时就地覆盖可变值切片。其他结果照旧处理。它要求在调用回调前保存元数据，即使回调最终返回 Keep 或改变尺寸。GNU size 的 text 从 1,284,253 B 增至 1,288,865 B（+4,612 B）。

## Rust 嵌入式

direct.rs 使用公开 ByteStore 的 owned/borrowed 更新真实存储，64 个键分布到默认 256 分片，每个格子 2,097,152 次调用，每步检查前值并在结束核验 64 个最终值。四臂为 b100、冻结、同冻结 ELF 再跑、单因素。四个顺序依次轮转再反转，合计 160 格、335,544,320 次调用。Linux 线程 CPU 成对中位数如下，越低越快。

|操作|冻结/b100|同一冻结 ELF 重复/冻结|候选/冻结|候选/同一冻结 ELF 重复|
|---|---:|---:|---:|---:|
|8 B 键，owned，同宽 8 B|1.478|1.051|0.613|0.619|
|8 B 键，borrowed，同宽 8 B|1.530|0.851|0.682|0.781|
|8 B 键，Keep|1.117|0.970|1.148|1.159|
|8 B 键，owned，每轮交替 8/9 B|1.335|1.073|1.152|1.142|
|32 B 键，owned，同宽 8 B|0.923|0.975|1.060|1.127|

两种同宽紧凑写在 8/8 配对中都减少 CPU。8/9 B 交替写 8/8 比冻结更慢。Keep、长键和同 ELF 重复揭示了附加条件与测量变异。结论仅适用于触发这些调用条件的操作。

## 实际 TCP

panel.py 每次启动一个真实进程，将服务固定在 CPU 4/5，客户端固定在 CPU 6。每个分组完整覆盖三臂的六种排列。三臂为冻结、同一冻结 ELF 再跑、单因素；检查每次响应与全部最终键。每轮单机串行，文件系统相同的正式面板共 108 个进程。下表取候选/冻结的成对中位数。P99 单位为一个完整管线的发送至最后一个回复，P1 对应一个命令。PSS 是负载后的服务进程值。

|模式/操作|墙时|同一冻结 ELF 重复/冻结墙时|服务器 CPU|批 P99|PSS 差 KiB|
|---|---:|---:|---:|---:|---:|
|Memory INCR，8 B 键，P64|1.020|1.037|0.990|1.067|+86|
|Memory INCR，8 B 键，P1|0.922|1.092|0.918|0.828|−6.5|
|Memory INCR，32 B 键，P64|0.934|1.002|0.932|1.121|+78|
|Memory SET，8 B 键，P64|1.035|1.073|0.955|1.141|+34|
|Write INCR，8 B 键，P64|0.988|1.150|0.956|1.030|+12|
|Sync INCR，8 B 键，P64|1.093|1.025|0.920|1.232|−10|

正式面板的 P64 小键 INCR 候选/重复冻结墙时为 0.975，服务器 CPU 为 0.990。与两次冻结对照综合看，实际命令路径的速度未稳定变好。早期 panel-mixed-executable-filesystems 的 108 个进程将冻结 ELF 与候选 ELF 分别从 ext4、tmpfs 运行，文件页可能有不同共享条件。该组完整保留供排查；它出现的 P1 1.155× 回退及 +489 KiB 的 P64 进程 PSS 差在正式面板未复现。不能将两组间的差异仅解释为文件系统类型。

## 正确性及复现

候选库 cargo test --release --locked --offline --lib --all-features 通过 65 项，2 个仅供子进程调用的入口按测试定义忽略。真实 TCP Memory、Write、Sync 都覆盖 8→9→10→9、跨位数字符串、溢出、非数字、到期后从零重新创建。SET PXAT、PTTL 与调用两端的墙钟夹逼核验期限，容差 4 ms。Write/Sync 杀进程重开并核实完整状态与原期限。最初驱动尝试了服务尚未实现的 PEXPIRETIME，未进入计时；正式驱动使用产品已支持的 PTTL。

归档含冻结/单因素服务 ELF、三份直接调用 ELF、研究补丁、完整原始 JSONL、两次 TCP 面板、构建/测试记录及 SHA256SUMS。Rust 1.100.0，Cargo --release，Linux x86-64。生产服务保持原实现。解包后可执行下列命令；将仓库路径及允许的 CPU 按本机配置替换。

```sh
python panel.py elf/a elf/b local-panel --servers 4,5 --client 6
python contract.py /path/to/nazo-state elf/b local-contract.json
mkdir -p local-direct
python direct.py local-direct ./elf/direct-P ./elf/direct-A ./elf/direct-A ./elf/direct-B
```

direct.py 固定 CPU 7，需在许可核不包含 7 的机器上改为许可核。由源码重建时，对冻结树和 b100 各自使用空的 CARGO_TARGET_DIR 编译 nazo-state-server，在另一份冻结树上应用 compact-same-extent.patch；用 build-direct.sh 提供各自 target 和输出路径。build-direct.sh 支持本轮 Cargo 1.100 输出目录布局。
