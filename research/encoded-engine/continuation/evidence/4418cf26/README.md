# 第四轮冻结实测

托管作业检出 4418cf2685dcedfa5831b2ae2d3f773f25363cc7，运行时 src tree 9f94709459a55a1f842507c29f2264541db3575d。这里的六份压缩包保存各自原始 CSV、驱动及 ELF 身份和主机信息，每包长度与 SHA-256 均与托管日志核对。与第三轮使用相同的各臂定义。`python3 ../0c263b82/paired.py . > paired.csv` 可在本目录重新导出配对统计。末尾不够长的分位数保留空值，极短阶段的 schedstat CPU 计量不能分辨细小差别。

另在真实 ext4 服务上以 SHA-256 为 1d93382ad3be4d2bb115c6e70075c3ca5c60f1381cd994e34587044db5b6b1e5 的最终本地 release ELF 运行 churn.py 256。三种模式共 835,584 条计数命令。每个 epoch 另有全键字节和期限检查，Write 和 Sync 每轮另有同步和 checkpoint，checkpoint 后再产生一段已确认的 WAL。两个持久化模式各有 32 次 SIGKILL 后重开并检查，包含最后一次只读核查。churn.csv 是每个进程与 epoch 的记录，另有不同源码的延长压测归于上一轮。

[托管对照](https://github.com/nazozero/nazo-state/actions/runs/47764539683) · [候选正确性 CI](https://github.com/nazozero/nazo-state/actions/runs/47764532488) · [配对统计](paired.csv) · [最终服务压力](churn.csv) · [字段回滚单因素](../field-scratch/README.md)

精确服务二进制、16 个跨版本组合、断裂 WAL 和真实 I/O 故障的独立核验另行归档。[报告](exact-service.md) · [原始数据与 ELF](exact-service.tar.xz)
