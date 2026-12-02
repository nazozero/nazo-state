# 重跑 sweep 唯一源码差异

复用父目录记录的 Docker 镜像、CPU 掩码、官方依赖锁和 726dd6b3 的 `/work/atomic82/candidate.tar`。复制本目录 `patch.py`、`sweep_probe.rs`、`drop_order.rs`、`build.sh`、`run.py`、`prepare_followup.py`、`build_followup.sh` 到新 `/work/sweep84`。

~~~sh
cd /work/sweep84
sh build.sh
taskset -c 9 python3 run.py
sh build_followup.sh
~~~

`build.sh` 执行四个隔离构建，两臂各有 plain 与独立 allocator 模式。只在候选应用单行投影补丁。`drop_order.rs` 只在私有测试复制件中编译。初始计划含故意保留的旧门夹具失败，完整补测仅复跑受影响的形状并增加与读争用形状等价的单 shard 无读控制。正式比较之前生成计划，所有实际运行保留源/ELF、请求量、输出指纹、验证和 CPU 预算。本目录保留完整紧凑收据，容器保留原始 stdout/stderr。峰值采用 /proc/<pid>/status VmHWM，当前 PSS 取 smaps_rollup。公开 sweep API 内没有额外测点。
