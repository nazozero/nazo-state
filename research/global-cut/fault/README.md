# 显式整库恢复点故障验收

在带 F3 候选引擎的 Linux checkout 根目录运行 `bash research/global-cut/verify.sh`。需要 Rust 1.100、已缓存的 Cargo 依赖、C 编译器和 Python 3。测试调用公开的 Engine API，以临时目录隔离数据。Linux 动态库只在故障子进程内暂停真实文件操作，性能测量不加载此库。

0js 的 Linux 5.4.241 x86_64、overlay 文件系统、Rust 1.100.0 运行产生 47 条 JSON 记录。运行时文件及 Cargo 输入的实测 SHA-256 见 [source.sha256](v2/source.sha256)。

| 记录 | 检查 |
| --- | --- |
| [main.jsonl](v2/main.jsonl) | 同一活实例连续保存三次，分片序号依次为 [4,4]、[8,8]、[12,12]。活分片再各轮换两次仍可恢复已确认归档。全库 selector 更名前后分别 SIGKILL，恢复旧代和新代，两个分支都可以重试。归档锁冲突可重试。选中的 7 个文件分别缺失、截短及翻转末字节，6 个文件替换为旧代有效对应文件，以及 2 个 WAL 在有效帧边界整条丢失，均拒绝恢复。 |
| [rotation.jsonl](v2/rotation.jsonl) | 归档复制线程停在首个分片 manifest 同步处，此时同一引擎的两个活分片各完成两次后台镜像轮换，恢复仍呈现截点旧值。恢复返回的引擎能继续轮换并形成可用的新归档。最终恢复目录原子安装前后分别 SIGKILL，目标路径分别不存在和可打开为完整恢复值。竞争者先创建了目标时，其目录和内容保留。 |
| [edges.jsonl](v2/edges.jsonl) | 已打开的活库 WAL 在保存前发生位错，最终候选拒绝确认，新值断言如期失败，已确认旧值恢复成功。恢复未提前创建最终工作目录。 |
| [swap.jsonl](v2/swap.jsonl) | 两个独立写入的有效库同为 cut [4,4]，等长 WAL 为 167 字节。用一个库的完整有效 WAL 替换另一个库的 shard-0 WAL，最终候选拒绝。 |

[rejected-edges.jsonl](rejected-edges.jsonl) 与 [rejected-swap.jsonl](rejected-swap.jsonl) 保留早期候选的三个失败见证。初次发现源 WAL 错误确认和目标目录过早暴露时，实测源码在 [pass-1.sha256](pass-1.sha256)。同形完整 WAL 替换的失败版本在 [fixed.sha256](fixed.sha256)。

这些结果覆盖进程终止和本机文件系统可观察的恢复行为。真实断电、控制器缓存、多平台支持及性能另行验证。CRC 面向非对抗性损坏。
