# 会话 F：未启用分布式能力的单机成本实验续接

## 真实断点

本目录保存中断前已经准备的实验输入、首次静态失败和最后通过记录。
原方案尚未执行生产构建或性能测试。接管时专项分支
`research/pr158-session-f-modularity-perf-20261211` 不存在，按该分支查询的
Actions runs 数量为 0。当前新增的验证也只有 Python 静态检查，**性能样本仍为 0**。

生产源码固定为 `b266f875110e982443b9a03512973e52739253b2`，tree 为
`fdb8ed7628d349d3f605cf721b0860a52cf4f99a`。这次准备没有修改产品源码，
也没有重放已完成的 Cluster health 性能面板。

## 唯一实验变量和范围

两臂使用同一 b266 checkout、Cargo.lock、构建目录、编译器和 profile。
两台被测服务均按 standalone 启动，没有运行时 Replication、Cluster 或
Sentinel 配置。A 使用默认能力；B 使用
`--no-default-features --features vector,timeseries,probabilistic`。
因此只移除服务 Replication/Cluster/Sentinel 以及核心 Replication；
JSON、Search、Lua 和全部其他本地默认能力保持。

冻结面板为 **TCP / native Memory / standalone**：GET、MIX50 × C1、C4，
P16、32B 值、每客户端 64 个键；每格 AA6 后 AB6，共 96 cells。
沿用原 driver、测量边界、容量预检、资源回收、统计和预声明 AA 门。
完整构建和测量顺序执行，所有原始成功、失败及不利样本保留。

此面板没有 Embedded、Write/Sync、实际复制吞吐、主从切换负载或长期稳定性
结果。其数值仅描述同源码下这三项能力一起关闭的差异，不分摊为各模块独立
成本，不替代 A 的组合源码/default-feature 回归验收，也不与 health 实验比值
相乘。P99 是闭环 P16 整批直方图的分位上界，不是单操作或生产 P99。

## 原始证据

| 文件 | 含义 |
| --- | --- |
| `modularity-perf-bundle.tar.xz` | 中断前原始冻结 bundle，33,540 bytes，SHA-256 `67cb98a60559168c3a2d5093461a4f82d5d2ca4e55311da5ec84c6df10b34cdd` |
| `original-static-reports/static-checks-v1-failed.json` | 首轮 27 项静态检查中的一次 synthetic 测试失败；并非数据库或性能失败，原 traceback 保留 |
| `original-static-reports/static-checks.json` | 修订后 30 项静态检查通过，原 stdout/stderr 同目录保留 |
| `prepare_sources.py`、`prepare_ci.py`、`write_metadata.py` | 中断前构造原 bundle 的脚本原字节；其旧绝对路径按原样保留 |
| `provenance.json` | 原始 source/tree、bundle、报告和脚本身份，以及此次续接的范围 |
| `resume-static-checks.json` | 从此次独立研究工作树运行的 30 项静态检查，0 失败、0 错误 |

运行静态检查时，harness 将任何未 mock 的 `subprocess.Popen` 调用直接当作
失败；没有启动 Cargo、rustc、数据库服务或 wire driver。此次另核对原 bundle
的 11 个冻结输入 hash、5 个 Git 来源文件 hash，以及 6 个继承测量函数 AST
hash，均相同。新研究目录不修改原失败或旧结果。

## 后续执行入口

独立工作树为 `modularity-f`，本地分支为 `work/pr158-f-modularity`；其 Git
父提交仍是 b266。完整方案和运行参数见
`tools/research/pr158_session_f_modularity_perf/README.md`。
发布后的专用 workflow 是
`.github/workflows/pr158-session-f-modularity-perf.yml`，仅在上述专项远端分支
的相应路径 push，或显式 workflow_dispatch 时执行。

workflow 会复制冻结研究脚本，再在隔离目录检出精确 b266，用同一路径顺序
构建 full/reduced，核对实际 Cargo artifact features、依赖身份及产物字节，
然后才进入 AA 和 AB。预定 AA 门失败时保留证据并停止，不能因没有 AB 而改写
旧数据或调整门槛重报。

本地采用 sparse checkout 节省空间。**禁止在此目录直接运行
`source_manifest.py freeze`**，它会删除磁盘上未检出的旧条目。
发布者应从完整 staged Git blobs 更新 source manifest，并保留未检出路径；
这属于发布准备，不改变产品实验变量。本次准备没有更新该清单、推送分支或
启动远端研究。
