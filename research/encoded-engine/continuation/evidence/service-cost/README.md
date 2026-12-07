# TCP 条件覆盖、分片对齐与对象生命周期

三个单因素以 e51fb83d206799dd69afe2ffc4febdf309d10b6a 为直接对照。xx/xx.patch、alignment/remove-table-alignment.patch 和 alignment/shard-alignment.patch 分别单独应用。同一版本的 release 服务 ELF、嵌入式驱动、补丁、实验脚本、每个测量进程及全部汇总随包保存。elf/before 是三项试验的对照，elf/after 仅含 SET XX 变动，elf/natural 仅移除 Table 对齐，elf/outer-server 仅移除 Shard 的外层强制对齐。SHA256SUMS 可逐文件核对。

## SET XX 命中时借用输入

两个 API 的共同合同是先在同一分片锁内判断值是否存在且存活，成功写入清除原期限，Write 或 Sync 到达原确认边界后才成功应答。成功的同宽 512 KiB 覆盖使用借入缓冲向已有表值复制，仍然需要复制该载荷及编码完整 WAL。Memory 的显式覆盖实现原样执行。

三组各六轮，分别为两次原/候选及一次字节相同可执行文件的原/原。每轮交替先后，覆盖 Memory、Write、Sync，各测 8 B 和 512 KiB 四连接同键换值。总计 216 个计时服务器。首次服务器绑定 0–3、客户端 4–7；随后两组服务器绑定 0,1,3,4、客户端 5–8。单独的 72 行合同及分配记录也保留，重复行按对应 ELF 归属。比较前应先核对各组 identity.json。

| 512 KiB 工作负载，配对候选/原始 | 第一次 A/B | 同一 ELF A/A | 第二次 A/B |
|---|---:|---:|---:|
| Write 耗时 | 0.630 | 1.035 | 0.771 |
| Write P99 | 0.604 | 0.853 | 0.853 |
| Sync 耗时 | 1.282 | 0.807 | 1.132 |
| Sync P99 | 1.351 | 0.499 | 1.397 |
| Sync PSS | 0.350 | 1.004 | 0.371 |

两次 A/B 的 12 对大值 Sync 进程 PSS 全部较低。32 次命中时两种持久化模式的 512 KiB 精确 malloc 调用 32→0，8 B 精确调用 64→32。32 次丢失键 XX 的精确调用在两模式皆为零。计数只针对 glibc malloc 的这两个请求大小；测量吞吐时未装载计数器。现场验证了不存在和已过期时跳过更新及 WAL，成功条件写清除截止时间，Write / Sync 在 SIGKILL 后恢复。WAL 首部 EIO 令两模式拒绝且重开得到旧值；Sync 完成 fdatasync 后注入 EIO 使客户端得到失败，但重开得到新值。两臂现象一致。考虑 Sync 耗时和 CPU 的不利数据，当前保留为实验。

## 分片与物理表的对齐

初始布局的外层 Shard 对齐为 128 B，Table 对齐为 64 B。直接反汇编证实 Shard 数组的分配量为 n×384 B。移除 Table 的 64 B 对齐得到 n×256 B；保留 Table 对齐并仅删除外层强制对齐得到 n×320 B。代码见各自单行补丁，反汇编见 alignment/shard-alloc-disassembly.txt。

每组包含原版、同一原版重复、候选。六轮覆盖三臂的全部排列。四个嵌入式调用者对共享单键、四个独立键或 8192 键执行纯读、定长字段自增、7/8 读加 1/8 字段自增，结束时验证全键集递增总数。每个常规进程执行 524,288 次操作。另有 32 个小实例及单个 65,536 分片实例的生命周期 PSS。正式 CPU 使用各线程 CLOCK_THREAD_CPUTIME_ID 之和。更早的 schedstat 短窗口面板保留为诊断，短于调度量子的 CPU 数据受计时器更新时机影响。每 256 次操作抽样一个延迟。线程在四核亲和集合内由调度器分配。

* 移除 Table 的对齐后，32 个 256 分片实例的增量 PSS 六对配对中位数少 1,048 KiB，共享单键读取的耗时为 1.794×，六对全部更慢；CPU 1.888×。原先 schedstat 面板的同一格耗时 1.899×，六对也全部更慢。拒绝该项改变。此处未采集缓存一致性事件，不能确定微架构根因。
* 仅移除 Shard 的外层强制对齐，32 个 256 分片实例增量 PSS 配对中位数少 510 KiB，单个 65,536 分片实例少 4,100 KiB。每个默认实例在分片数组上恰好节约 16 KiB。短样本共享读耗时/CPU 为 1.065×/0.996×，独立四键写耗时 0.756×，8192 键写耗时/CPU 为 1.094×/1.080×。后两项在各自六轮内方向一致。用相同 ELF 的独立长样本每进程 4,194,304 次操作，独立四键写变为 0.990×/1.044×，8192 键写变为 0.952×/1.011×，共享读变为 0.853×/0.892×。可采用该项固定内存节省，未见一个时间倍率跨两个样本长度保持稳定。
* 各布局另有 126 个 TCP 进程，包含共享/独立键、Memory/Write/Sync 及 Memory 小键条件递增。验证每个响应、最终值及写入序列。每种变体另运行 52,224 条确定性混合命令，对照字节与期限模型逐次核对，并在 Write、Sync 的中途与结束处强杀重开。详见逐运行原始文件和各自六对范围。吞吐或尾部结论不从单次全进程 PSS 推导。

## 复现

在 e51fb83 的同一 checkout 和 Cargo target 目录设 CARGO_PROFILE_RELEASE_DEBUG=0，分别构建 cargo build --release --locked -p nazo-state-server。保存未修改的服务 ELF 及 release/build/nazo-state/*/out/libnazo_state-*.rlib。每次只应用一份补丁，构建后保存对应服务及 rlib，恢复补丁再进行下一项。使用仓库和档案中的 puts.cc、研究驱动及 Linux 已有的 WAL 故障 shim。

* 把 xx/ 下的 xx.py、xx_alloc.c、probe.py 放在仓库 research/encoded-engine/tcp/footprint/。运行 python3 路径/xx.py /abs/before /abs/after /abs/result --scratch /abs/ext4。把两个 ELF 参数都设为 before 即得到 A/A。
* 用 alignment/source/build-embed.sh /abs/rlib /abs/cargo-target /abs/output 编译各自的嵌入式驱动。运行 python3 alignment/source/embed.py /abs/before /abs/candidate /abs/result/embedded.jsonl，另用 confirm.py 获得较长的六格对照。运行 python3 alignment/source/tcp.py /abs/repo /abs/server-before /abs/server-candidate /abs/result/tcp.jsonl /abs/ext4。summarize.py /abs/result 输出配对统计。脚本的 natural 臂指该研究目录的单因素候选，其实际身份见逐行 ELF SHA。四核 CPU 集合见本机收据，可在其他主机据实际硬件调整。
* 原仓库 research/encoded-engine/tcp/churn.py SERVER EXT4 OUTPUT.csv 16 用于两种对齐布局的恢复合同回归。不同 CPU、设备、OS 缓存及编译器需要独立的数值收据。
