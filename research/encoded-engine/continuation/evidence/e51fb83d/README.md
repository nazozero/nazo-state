# 第一次独立托管测量

工作流检出 e51fb83d206799dd69afe2ffc4febdf309d10b6a。每个压缩包是同名作业归档的逐进程收据，已经按其日志公布的 SHA-256 核对。不同作业的 runner 和二进制应分别比较。main 是 fa058c81，直接编码基线是 b100afcb。

- embedded、tcp 和 fields 运行生产候选。fields 的两键数据来自独立于 embedded 的另一套 release 构建。fields 的 native 字段对照使用可共享尾部的 Arc。
- pair 是在同一生产源码上额外应用 pair-extent.patch 的隔离对照。
- layout 的第四臂在 b100afcb 单独应用 wide-key-tail.patch，候选臂仅包括显式空表收缩等已经进 e51fb83d 的改动。
- recovery 作业的驱动与旧接口未编译通过。错误 E0277 位于逐字节核验代码，旧接口返回 &Vec<u8>。该包只有源与环境身份，没有性能样本。后续固定两个接口均比较 slice。
- report 中计时包含各自脚本的工作。极短阶段的 schedstat 含零值，不能把它读作零 CPU。字段 Sync 512 KiB 的每进程 128 项交替出现较慢的 P99，未据此将方向归因于源码。

[六个作业和原日志](https://github.com/nazozero/nazo-state/actions/runs/47760931084)
