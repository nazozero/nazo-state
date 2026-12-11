# 会话 F：Cluster health 最终源码 CI 复核

审查对象为 [d32fd2cd5c33302d987ed036dec9d2d4bf345c77](https://github.com/nazozero/nazo-state/commit/d32fd2cd5c33302d987ed036dec9d2d4bf345c77)，对照其直接父提交 88bfef3ae790f79136b24277bc0185113d4b395e。原始 CI 为 [48785969544](https://github.com/nazozero/nazo-state/actions/runs/48785969544)，push 事件、attempt 1，最终 success。工作流完成时间为 2026-12-11 21:00:00（Asia/Shanghai；GitHub UTC 13:00:00）。

**结论：最终源码的两个必需 CI job 已真实成功，四项 health 语义测试实际执行并通过；完整服务 lib 为 168 通过、1 忽略。** 此复核只补最终源码门，不产生或放大任何性能结论。

## 原日志与整套测试范围

correctness job 149986308192 实际运行 Rust 1.100.0、全 workspace / all-targets / all-features Clippy，并以 -D warnings 完成。原日志在 Clippy 自身 step 内有 Finished dev profile；随后其他 reduced-feature 测试中的普通 warning 不混入此 step。

四项 health 测试位于以下实际命令中的 nazo-state-server lib 测试可执行文件，而非列表、metadata 或零匹配结果：

    cargo +1.100.0 test --workspace --all-features --locked

| 完整测试名称（前缀均为 cluster::health_tests::） | 原日志结果 |
| --- | --- |
| health_matches_reference_across_roles_failures_and_liveness | ok |
| health_matches_reference_with_five_primaries | ok |
| health_ignores_replica_slot_copies_and_slotless_failed_primaries | ok |
| health_matches_reference_during_slot_and_role_transitions | ok |

服务 lib 开始行宣布 running 169 tests；该可执行文件的最终、未过滤总结果为：

    168 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out

唯一忽略项为 native_io::linux::ring::tests::readiness_rearm_cancel_and_slot_reuse，日志理由为 requires an io_uring-enabled Linux kernel。不能把它计为通过。此段中还含 6 个 Sentinel 子进程的“1 passed / 168 filtered out”结果；复核按可执行文件边界以及最终未过滤 summary 识别整套结果，没有相加或取第一个 summary。后续 src/main.rs 的零测试结果也没有被当成服务 lib 证据。

release-correctness job 149986307549 实际完成：

    python3 tools/release_observe.py cargo +1.100.0 build --release --workspace --locked --config "$SERVICE_CGU"

原日志包含 Finished release profile [optimized + debuginfo] 及 command-returncode=0、shell-status=0。源码默认 release profile 为 ThinLTO、debug=1、全局 codegen-units=1；CI 保留既有 service 包 codegen-units=128 覆盖、构建 jobs=2、incremental=0。此命令采用默认 features，没有 LTO-off 覆盖。ThinLTO 结论依据冻结源码 profile、原命令、该 step 记录的环境及构建成功结果；没有声称对 ELF 作了反汇编鉴定。

该 job 的 Linux admission、grouped WAL、Write 合约、directory-sync、bounded durable batches 故障验证 step 均 success，原日志完整保留。Write 和 bounded durable 的辅助 Rust 测试二进制由各自 test 命令构建；不把这些步骤统称为全 workspace release 单测。

optimized-correctness 与 native-service 在此分支 push 中均 skipped。因此本次不增加 optimized workspace test、macOS 或 Windows 的实跑声明。

## 源码等价边界

88bfef3 → d32fd2cd 的**唯一产品源码改变**是：

    - live >= primaries / 2 + 1
    + live > primaries / 2

两个计数都是 usize。令 q = floor(primaries / 2)，整数关系 live >= q + 1 与 live > q 等价。对任意可表示的 usize，q + 1 仍可表示，因为除以 2 先于加 1；此改写也不引入原表达式的溢出差异。循环、节点过滤、fenced/coverage 判断及状态读取均逐字未改。

health_tests.rs 两头是同一 Git blob：d0b443cbf5af13e8247811b3ea30b23d1038cede。四项原语义 oracle 以及 Cargo.toml、CI workflow、release observer 均逐字相同。完整提交的其余文件变动为 source-manifest 更新和上一轮真实 Clippy 失败证据归档，名单保存在 source-review.json。

本目录保留 cluster.rs 两版、测试源码、Cargo profile、CI workflow 和 release observer 的完整源码文本，压缩在 source-blobs.json.xz。每份文本有 Git blob SHA-1、SHA-256 和字节数；可选 Git 复核进一步核对提交父链、根 tree、所有 changed files 和完整文件内容。

## 无损保留与复算

correctness.log.xz 与 release-correctness.log.xz 无损保存 GitHub job-log API 返回的完整解码 UTF-8 日志。日志没有截取、去色或去除尾空格；只有解析时的内存副本去掉 ANSI 和时间戳。log-hashes.json 同时记录压缩包及解压字节的长度和 SHA-256。两个压缩日志合计 64,100 字节；源码快照压缩包为 18,864 字节。

Python 3.11+、标准库即可离线复算：

    python3 review.py --output offline-review.json

有包含这两个提交的 Git 仓库时，可再核对实际 Git 对象：

    python3 review.py --repo /path/to/nazo-state --output review-result.json

本次以 health-fix-f 仓库执行后一命令，**88 项证据一致性核验全部通过**。这里的 88 是日志/来源/边界审查断言数，不是新增的数据库测试数。review.py 不运行 Cargo、不启动服务、不跑性能，只读原日志和 Git 对象。review-result.json 保留每项核验名称及四个测试在完整日志中的行号。

既有 health 性能样本及 253,030 项 raw 复算没有重复执行。d32fd2cd 的 CI 门不会被当作新的性能基线、完整组合模块性能或新一轮 AA/AB 结果。
