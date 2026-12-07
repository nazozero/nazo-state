# 第二次托管测量

工作流实际检出 e2d1d359ee8b40cef37130a0d69f6d9f212e1248，六个比较作业全部完成。每包包括本作业原始逐轮记录、ELF 或驱动身份，以及主机信息。embedded 比较默认特性 LTO 程序；fields 的 tx.csv 另以包含持久化的 rlib 和独立消费端比较。不能跨程序用中位数相乘。

pair 用同一集成布局单独恢复以前的发布路径作控制。layout 的 prototype 臂仍是单独在 b100afcb 应用原型补丁，candidate 现在包含其集成版本。recovery 的 private 臂基于该提交另外应用 private-replay.patch，candidate 仍使用分片锁。每个 WAL 都先由 main 写入；密集删除的合法重复帧用于覆盖描述符最密的一侧。所有臂共用相同的预热文件，验证实际帧的精确边界，并逐键对比恢复内容。固定时钟和先由 Write 创建的普通 WAL 均写在驱动中；两种 opener 的结果不能替代新建并行 Sync 目录的故障与确认验证。

churn.csv 来自另行从同一 Git tree（28760bbda8e5faefad71ea6f6177bd306c2762a0）编译的本地 release 服务器；其 SHA-256 写在每行。实际调用 tcp/churn.py 256，每种模式 256 个 epoch，合计 835,584 条计数命令，另有全键和期限核查。两个持久模式各有 32 个被杀的数据生成进程并核查后续重开，包括最后一次仅核查的重开。此为短时压力数据。

[托管作业和原日志](https://github.com/nazozero/nazo-state/actions/runs/47761948517)
