# 会话 B：ring position 产品 CI 原始日志验收

## 身份与结论

- 远端产品 commit：`030bf898872f7a13059aa744416d4c419a1af903`。
- Tree：`9eaae57fa776248a78718111c731334860275876`；parent：`9282c53e288455277cdcaee80ec9246690f9c3bf`。
- 分支：`research/pr158-session-b-ring-position-20261211`。
- Run：[`48785348367`](https://github.com/nazozero/nazo-state/actions/runs/48785348367)，attempt 1，事件 `push`。
- 首次实际查询：2026-12-11 12:56:05 UTC / 20:56:05 Asia/Shanghai，run 尚在运行。完成态实际查询：12:58:46 UTC / 20:58:46 Asia/Shanghai；run `updated_at=12:57:25Z`，`completed/success`。
- 审计时钟：2026-12-11 13:01:13 UTC / 21:01:13 Asia/Shanghai，见 `clock-audit.json`。

**完成的 correctness 与 release-correctness 日志均验收通过；这不包含被 push 条件跳过的两个 job，也不构成性能结论。** 两份日志的 checkout 都打印了精确产品 SHA，最终 API 状态为成功，实际 gate 输出和任务清理末尾均存在。

| Job | 实际 ID | 最终状态 | Steps |
|---|---:|---|---:|
| correctness | 149984146803 | completed / success | 21 |
| release-correctness | 149984147307 | completed / success | 15 |
| optimized-correctness | 149984149265 | completed / skipped | 0 |
| native-service | 149984149988 | completed / skipped | 0 |

`optimized-correctness` 和 `native-service` 因 feature-branch push 条件跳过，不能表述为 optimized workspace 或 macOS/Windows runtime 测试通过。

## 完整日志、取得方式与身份边界

日志由 GitHub connector 的 `fetch_workflow_job_logs` 返回完整解码字符串，接收后先保存，再做选择性显示与解析。保存文件是这些字符串的 UTF-8 编码，保留 ANSI、时间戳、所有返回行和末尾换行；**不是原始 HTTP 响应字节**，不声称取得了跳转链上的原始响应体。原始完整日志不含 provider 截断标记；保存后的 UTF-16 代码单元数、LF、CR、末尾换行与直接返回内容逐项匹配。选择性审计显示曾受输出预算截断，未影响已经保存的完整正文。

| 文件 | Bytes | 行数（LF） | SHA256 |
|---|---:|---:|---|
| `ring-position-48785348367-correctness-149984146803.log` | 363874 | 4418 | `9d64de2a333fa11214dd1046312e4b6feb943f35a6b02c9662f2df8d0dece48e` |
| `ring-position-48785348367-release-correctness-149984147307.log` | 139073 | 951 | `d16fe3fb07d0849278e902cc850a6f937bbfbbde5a60406cd48504a2548ac5a0` |

两份日志均含 `Post job cleanup.` 与 `Cleaning up orphan processes`。`acquisition.json` 保存获取接口、job ID、字符/行形状、字节数与校验和。`run-initial.json`、`jobs-initial.json`、`run-final.json`、`jobs-final.json` 保留真实状态快照；job API wrapper 返回其状态与 steps，并非另行下载的 HTTP 响应原字节。只做了一次完成态复查，没有忙轮询或重新获取已完成 release 正文。

## 实际 correctness gates

- 两个 job 的 source identity gate 均报告 `passed=true`、**2417 files**、`failures=[]`。
- fmt 与 `clippy --workspace --all-targets --all-features --locked -- -D warnings` 的 step 完整成功。
- Pure Rust dependency audit 报告通过，四个目标均无 violations：`x86_64-unknown-linux-gnu`、`x86_64-apple-darwin`、`aarch64-apple-darwin`、`x86_64-pc-windows-msvc`。这是依赖审计范围，不是四平台运行验证；原 receipt 明确 WASI 未验证。

下表是每组日志中 Rust `test result` 的执行记录合计，包含不同 binary/doc/subprocess 记录和跨 feature 重复，**不是全局独立测试数**。

| 测试组 | Passed | Failed | Ignored | Filtered | List 记录 | Sorted-set 记录 |
|---|---:|---:|---:|---:|---:|---:|
| nazo-state / no-default-features | 162 | 0 | 0 | 0 | 3 | 6 |
| nazo-state / persistence | 275 | 0 | 8 | 0 | 5 | 7 |
| workspace / all-features | 667 | 0 | 11 | 36 | 5 | 8 |

五组 reduced-capability 实际通过数按 Sentinel / Vector / TimeSeries / Probabilistic / combined 顺序为 **3 / 4 / 3 / 4 / 14**，均 0 failed、0 ignored；filtered 分别为 60 / 68 / 70 / 71 / 58。

Acceptance 同一 step 的 fmt、Rust tests、clippy 和 Python unittest 均实际执行：Rust 合计 **19 passed / 0 failed / 3 ignored**；Python `Ran 11 tests`、`OK`。`correctness-gates.json` 与 `audit.json` 保存逐 gate 的精确日志行号、每条结果和测试名。

## 9282 实际继承的 list 和 sorted-set tests

该分支从 9282 独立起步，list 模块只有以下 **5 个独立测试**，在三组中实际执行 **3 + 5 + 5 = 13 次**，全部 `ok`。没有后续 skip / skip-inline / skip_many / single-read 分支的新增测试；不能沿用上一候选 list 12 项的说法。

| List 测试（`native::list::tests::` 前缀） | no-default | persistence | all-features |
|---|---|---|---|
| `deque_delta_wal_reopens_and_checkpoint_retains_logical_order` | feature 未启用 | ok（行 2404） | ok（行 3111） |
| `ordered_ring_edits_reuse_one_private_value_and_keep_individual_redos` | feature 未启用 | ok（行 2376） | ok（行 3106） |
| `rejected_or_unwinding_journal_never_publishes_partial_ring` | ok（行 1952） | ok（行 2377） | ok（行 3107） |
| `ring_cursor_rejects_truncated_remaining_records_before_publication` | ok（行 1953） | ok（行 2378） | ok（行 3108） |
| `ring_model_covers_wrap_growth_reclaim_and_non_deque_edits` | ok（行 1989） | ok（行 2380） | ok（行 3109） |

另有三个公共 list 相关测试在三组中各执行一次并通过：`collection_mutations_preserve_deadlines_and_delete_empty_aggregates`、`bounded_replies_abort_before_mutation_and_visitors_stop_early`、`list_batch_pop_preserves_state_on_reply_rejection`；其 9 次记录独立列在 JSON 的 related_list_tests 中，不塞入上述模块 13 次计数。

Sorted-set 模块记录分别为 6 / 7 / 8。三项 `pop_tests` 在三组中均通过，覆盖保留编码区间字节/顺序、长成员与非规范行、noop/partial/full pop 完整验证；metadata/WATCH lifecycle 也在三组通过。持久化 lookup publication 在 persistence 与 all-features 中通过；Write/Sync pop reopen lifecycle 在 all-features 中通过。逐名逐行见 JSON。

## Ignored、filtered 与跳过边界

持久化组的 8 条 ignored 包含 subprocess/fault entrypoints：`commit::tests::crash_group_writer`、`journal::tests::crash_writer_subprocess`、`crash_writer`、`retry_open_after_parent_sync_failure`、`owned_many_fault_worker`、`deadline_ack_writer`、`checkpoint_failure_fences_inflight_write_barrier`、`write_fault_worker`。All-features 另有 `disk::tests::child_checkpoint_publication`、`cleanup_panic_child` 和要求 io_uring-enabled Linux kernel 的 `native_io::linux::ring::tests::readiness_rearm_cancel_and_slot_reuse`，合计 11 条 ignored。

部分入口由父测试或专门 fault runner 调用，但顶层 ignored 记录仍按 ignored 计，不能改记为顶层 pass。Acceptance 的三条 ignored 是不同测试 binary 中的 `resp::tests::valkey_reference_semantics`，要求显式提供 disposable Valkey 实例。io_uring 与这些外部 Valkey 顶层测试没有在本 CI 中取得普通通过结果。Filtered 也未计作通过。

## 实际 release / fault gates

- Release server 构建日志：`Finished release profile [optimized + debuginfo] ... in 5m 36s`，随后 `release-observe command-returncode=0 shell-status=0`。
- 保存的精确产品 `Cargo.toml` 指定 `[profile.release] debug=1, lto="thin", codegen-units=1`；workflow 对 server 包传 `codegen-units=128`。该命令没有关闭 LTO，属于默认 ThinLTO release build。
- Linux admission：实际报告 **27 controls passed**。日志中的 Bad file descriptor / Invalid argument 是注入测试输出，随后 gate 成功；没有 `##[error]` 注解。
- Grouped WAL / publication timing：保留 13 条实际检查记录，含 sync/group/write、POST_EIO、CUT、compact PERSIST prefix 和 published read-before-sync / dependent writer 等控制。这里称记录数，不把输出行伪称独立 Rust 测试数。
- Write prefix fault：**21** 个明确 `passed` 案例，包括 ENOSPC/EIO/partial/kill/checkpoint/barrier 等；完整名字见 JSON。
- Service contract：**5** 个模式 `memory / default-sync / sync / write / write-sync-fault` 的 JSON receipt 全部 `passed=true`。
- Directory sync：`passed=true, error=null`；bounded durable batches：put/delete × 6，共 **12** 个 fault 输出记录，step 成功。

`write_contract` 与 `owned_many_durable` helper 是 `cargo test --no-run` 构建，命令没有 `--release`，日志明确显示 `test profile [unoptimized + debuginfo]`。只把 admission / ordered pipeline / service contract 使用的 `target/release/nazo-state-server` 称为 release server，不能把整个 fault suite 或 helper 宣称为 release tests。

原日志 JSON receipts 已核；没有另外下载 Actions artifact ZIP 内的独立 receipt 文件。两份 job 均有 Node.js 20 action 被强制运行于 Node.js 24 的弃用 warning，原样保留；无失败 test result 或 `##[error]` 注解。

## 文件与验证范围

`audit.json` 是完整机器可读审计，`correctness-gates.json` 单列 correctness 分段；`source-030bf89-ci.yml`、`source-030bf89-Cargo.toml` 从精确产品 Git object 导出；`SHA256SUMS` 覆盖其余原始证据文件。CI run、源码 tree、原始日志和 API 状态均绑定同一远端产品。

本任务没有本机 Cargo、编译、产品测试、性能实验、共享 heavy.lock、产品修改、manifest 修改、Git commit/push 或 PR 评论。它只验收已经运行的远端产品 CI；不混入吞吐、P99、CPU、RSS 或其他性能结论。

## 解压和逐成员核验

本发布目录仅包含 `README.md`、`evidence-index.json` 和 `evidence.tar.xz`。归档使用 USTAR → XZ preset 4 / CRC64 流式写入，进程 nice 19；内含 `ci-ring-position-v1/` 下全部 16 个原始文件，另加 `SHA256-MANIFEST.json`，共 17 个普通文件成员。打包后已只读流式解包并校验每个成员的字节数及 SHA256，原 16 个源文件也再次核对未变。

```sh
tar -xJf evidence.tar.xz
```

首先查看 `ci-ring-position-v1/SUMMARY.md` 和 `ci-ring-position-v1/audit.json`；原始日志名和身份在 `acquisition.json`，逐 gate 与逐测试名位于 `correctness-gates.json`。可在解压目录执行：

```python
from pathlib import Path
import hashlib
import json

manifest = json.loads(Path("SHA256-MANIFEST.json").read_text())
for item in manifest["files"]:
    data = Path(item["path"]).read_bytes()
    assert len(data) == item["bytes"]
    assert hashlib.sha256(data).hexdigest() == item["sha256"]
print(f"verified {len(manifest['files'])} original evidence files")
```

`evidence-index.json` 绑定 archive、清单、README、run/commit/tree、两个实际 job、两份完整解码日志与两个 skipped job。校验清单覆盖原文件，index 另绑定清单本身的 SHA；没有自引用 hash。此包仍然只说明产品 CI 的实际执行范围，不添加性能结论。
