# 最终源码的本地干净构建

使用仓库固定的 Rust 1.100.0、原 Cargo.lock、空 target 和离线依赖执行了格式检查、所有目标/特性 Clippy（警告视为错误）、无默认特性、持久化、整个工作区全特性 debug 和 release 测试。四套主测试统计见 [counts.csv](counts.csv)。全工作区每套有 203 项通过、9 项标记忽略。日志还各包含两次已在主测试中计入的子进程；run.log 的简单汇总将它们也加进了 205，表格按主测试去重。

实际交付的 release 服务另在 ext4 上通过 26 项 Linux admission 检查，覆盖 Memory、默认 Sync、显式 Sync、Write 的管线/慢连接/恢复，以及写后屏障失败、封停和管线后缀抑制。运行程序、完整测试用例、忽略原因及故障结果见 [原始日志](local-logs.tar.gz)。仓库的 correctness CI 还执行 Write 前缀故障、目录同步、持久批次故障与验收驱动。
