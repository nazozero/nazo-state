# 第三轮冻结实测

六个独立托管作业实际检出 `0c263b82ad491a03004d97e66ad8e0d05338698d`。每份 tar.gz 均按工作流输出的长度和 SHA-256 核对。可以直接下载原包，包含 CSV、ELF 身份和 source.txt。运行 `python3 paired.py > paired.csv` 可重建逐指标的同轮配对统计。无样本或分母为零的行不计入比值，短线程 CPU 时间要按计时器分辨率判读。TCP 汇总使用该驱动自身的有效样本定义。

- embedded 的 baseline 是 main；pair 的 baseline 是把同一集成树的两键发布恢复到 e51fb83d；fields 的 previous 是 b100afcb，native 是 main。
- layout 的 control 是 b100afcb，prototype 为对 b100afcb 单独应用 wide-key-tail.patch。
- recovery 的 private 是同一冻结树只恢复描述符暂存的对照，两臂都使用独占构造。较早一轮的 private 是另一种对照，详见该轮 README。
- 服务独立复验另有本地冻结名 cf3dc2f5。该提交的整棵树与此托管版本一致。其正式数据与排除的先导数据分开保存。
- 精确坏帧与跨界专项使用 138 操作帧，附 [源码和结果](../replay-cursor/independent-review.md)。
- 主机是共享环境，文件缓存预热、服务端与客户端 CPU 亲和及确认语义均按各原始驱动。不同工作流的汇总不能当作一个进程的直接对照。

[托管作业](https://github.com/nazozero/nazo-state/actions/runs/47762866845) · [正确性](https://github.com/nazozero/nazo-state/actions/runs/47762860469) · [独立服务 ELF 和原始数据](frozen-service-verification.tar.xz) · [计数器独立实验](counter-cause.tar.xz)

在这个冻结版的本地 ELF 上，ext4 的延长生命周期测试每个模式实际完成 2,048 个 epoch、2,228,224 条计数命令，合计 6,684,672 条。每轮校验所有键的值与期限，Write/Sync 各通过 256 次强杀后重开。Memory 使用一个连续进程；持久模式每八轮重启。三个模式的进程文件描述符数始终分别为 17、9、20，线程数为 5、1、5。Memory 首四分之一与末四分之一的 PSS 中位数为 2,344 与 2,407 KiB。分模式阶段累计耗时为 20.35、28.69、795.39 秒。结果覆盖分钟尺度和重复重开，不能外推到多日驻留。此版与下一冻结版的服务可执行机器码段逐字节相同，完整 ELF、源码行号和测试批次仍独立标识。重新运行可调用 `python3 research/encoded-engine/tcp/churn.py SERVER EXT4_SCRATCH output.csv 2048`。原始 CSV 的 SHA-256 为 `072618c357b4cf4acbb4d07bca1f0d117d2c9ef4a55462d191153eb99c3f79e7`。[每个 epoch 的完整记录](extended-churn.csv.gz) · [各模式汇总](churn-summary.csv)
