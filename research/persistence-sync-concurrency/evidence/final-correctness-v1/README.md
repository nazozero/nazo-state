# S1 最终正确性门

**10 项命令全部通过，每项 exit code 均为 0。没有失败、重试或编译输入漂移。**
本轮针对根工作树中的 S1 draining-epoch 候选；不包含隔离工作树中的 S2 探索。
执行区间为 **2026-11-30 19:21:03–19:27:06 UTC**，区间包含等待共享锁的时间。

## 可引用的准确计数

以下计数来自完整 stdout/stderr 的复核结果 `count-review.json`。
`regular` 包括库单元测试及集成测试；doctests 单列。相同测试在不同构建配置下重复执行，
不把它们合并成独立用例数。

| 门 | 结果 | regular passed | regular ignored | doctests passed | 其他 |
|---|---|---:|---:|---:|---|
| root fmt | 通过 | — | — | — | exit 0 |
| root clippy，all targets/all features，deny warnings | 通过 | — | — | — | exit 0 |
| root test，no default features | 通过 | 40 | 0 | 2 | 0 failed |
| root test，all features，debug | 通过 | 83 | 7 | 2 | 0 failed |
| root test，all features，release | 通过 | 83 | 7 | 2 | 0 failed |
| directory-sync failure/retry | 通过 | 1 | 0 | 0 | 独立显式运行 ignored helper |
| acceptance fmt | 通过 | — | — | — | exit 0 |
| acceptance Rust tests | 通过 | 19 | 3 | 0 | 0 failed |
| acceptance clippy，all targets，deny warnings | 通过 | — | — | — | exit 0 |
| acceptance Python unittest | 通过 | — | — | — | 11 tests，OK |

all-features 的 7 个 ignored 是 subprocess/controller 入口：commit、journal、concurrent
writer、fault actor、crash writer、directory retry、TTL deadline writer。普通 crash 测试会启动
相应子进程；directory retry 在第 6 门显式执行，fault actor 的完整故障覆盖由既有独立
`fault-validation-v2` 与 `fault-handle-boundaries-v1` 收据提供。本轮没有重跑该故障矩阵。

acceptance 的 3 个 ignored 均为需要可丢弃 Valkey 实例的 `valkey_reference_semantics`。
本轮未设置 `NAZO_BENCH_VALKEY`。准确名称与原因均留存在逐套日志及 `count-review.json`。

### 计数分类更正

Rust 1.100 的一个 `Doc-tests nazo_state` 标题对应两个结果段：普通示例与 compile-fail 示例。
实际调用的 controller 初步按标题与结果段一一匹配，因而把第二个 doctest 误归入 regular。
三个 root test 门的原始 `receipt.json` / `summary.json` 初步计数因此分别为
41/84/84 regular、1 doctest，并带 `suite_name_count_matches: false`。

**最终准确计数为 40/83/83 regular、各 2 doctests。** `count-review.json` 已从原始日志重算，
核验日志 SHA-256、原始 controller 身份与全部 42 项编译输入，未重新执行任何测试。
完整原始收据和日志保持原样；`controller-invoked.py` 保留实际运行过的 controller。
当前 `../../correctness.py` 已修正分类，并提供只复核日志的 `--review` 模式。

## 实际命令

所有命令均以仓库根目录为 cwd。收据里的 cargo 路径是
`/home/agent/.cargo/bin/cargo`，Python 路径解析为当前 Python 3.12.14；下列使用等价短名。
每门完整 argv、排队/开始/结束时间、纳秒时间戳、exit code、日志哈希与执行 ELF 哈希
均在各自的 `receipt.json`，工具版本和环境在 `identity.json`。

```sh
cargo +1.100.0 fmt --all -- --check
cargo +1.100.0 clippy --all-targets --all-features --locked -- -D warnings
cargo +1.100.0 test --no-default-features --locked
cargo +1.100.0 test --all-features --locked
cargo +1.100.0 test --all-features --release --locked
python3 tools/acceptance/check_directory_sync.py --output research/persistence-sync-concurrency/evidence/final-correctness-v1/directory-sync.json
cargo +1.100.0 fmt --manifest-path acceptance/Cargo.toml -- --check
cargo +1.100.0 test --manifest-path acceptance/Cargo.toml --locked
cargo +1.100.0 clippy --manifest-path acceptance/Cargo.toml --all-targets --locked -- -D warnings
python3 -m unittest discover -s acceptance -p 'test_*.py'
```

控制器逐项持有 `/tmp/nazo-state-round5-timing.lock` 的排它 `flock`，每项结束后释放，
与遵守同一锁的 fixed-work 性能 paired blocks 串行执行。未测量或声称本轮测试的性能结果。

环境显式设置 `CARGO_NET_OFFLINE=true`、`CARGO_BUILD_JOBS=4`、
`CARGO_TERM_COLOR=never`、`PYTHONDONTWRITEBYTECODE=1`。移除继承的 `NAZO_*` 与
`LD_PRELOAD`，再为本轮设置 `NAZO_TEST_DIRECTORY` / `TMPDIR`。
临时目录位于 **`/workspace`，`/dev/vdb`，ext4**，不是 tmpfs；mount 证据在 `identity.json`。
所有门完成后该自有临时树为空并已删除，见 `temporary-retention.json`。

## 身份与目录同步边界

基准 Git HEAD 为 `af3f425c13d345e168eddb91dec60ee53baee237`，工作树包含 S1 补丁。
`source-identity.json` / `source-identity-after.json` 覆盖 42 项 root 与 acceptance 编译/测试/CI 输入，
每门另存 before/after 身份，全部一致。

| 文件 | SHA-256 |
|---|---|
| `src/commit.rs` | `95a5708e8ba55712b7e6c4ec6f304e3dd10d72087a56fe60c50682cba30cceba` |
| `src/journal.rs` | `a1936090d79a5778e34d83e63d6071aaa06175b0ce14d7750bfe28e4dddec305` |
| `src/durable.rs` | `0308a6a36a24788325be96e6150d488d7e58a242124eb9f8ddfbd0cbfbce62c8` |
| `tests/concurrent_durability.rs` | `9559474cf589237c10d4a55045ee2d723b417055b877c28f55e656b6f3ae05fe` |

Rust/cargo 均为 1.100.0，rustc commit `0ef1bc386059596dada8fb65b50425aab2ea637a`；
Clippy 为 0.1.100，rustfmt 为 1.11.0-stable。完整版本字符串保留在 `identity.json`。

目录同步 gate 的编译、helper build、helper execution 均 exit 0。
父目录事件按顺序为 `injected-eio` → `successful-resync` → `ack` → `successful-resync`，
证明失败 open 的后续重试在 ACK 前重新同步父目录。helper ELF SHA-256 为
`ddbbc1c627b734072390a8668e0d988707c9bc8296af5fd54f46f6674a81754f`。
这是 Linux syscall interposition 的合成 EIO 与实际文件操作验证，不是物理断电认证。

## 剩余包装步骤

本轮按要求**没有执行 `tools/source_manifest.py freeze` 或 `check`**。
最终文档与交付物冻结后由主任务执行。门中不修改生产代码、原始 acceptance 工具或源清单。

只复核本轮保留日志、避免重跑通过的门：

```sh
python3 research/persistence-sync-concurrency/correctness.py --review
```

`count-review.json` 是计数引用入口，`summary.json` 是保留的原执行状态汇总，
各编号子目录包含完整日志与未经改写的命令收据。
