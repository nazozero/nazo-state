# 48854468538 后置审计启动清单

仅依据 `demand-reuse-audit-ci` 的实际模板、下载入口与 workflow 静态核查；未查询新 run 结果或 artifact。当前模板仍为 `frozen:false`，五个实际字段均为 `UNFROZEN`。

## 1. 源 run 完成后由 root 固定 API 元数据

读取 `/repos/nazozero/nazo-state/actions/runs/48854468538` 及该 run 的目标 artifact 元数据，保留原 JSON。先确认 run `status=completed`、head 为 `2738c1de0b52c206a9b7ccc928464f9f62fbaa47`、分支为 `research/pr158-session-d-demand-reuse-20261211`、仓库与 run ID 相符；artifact 名为 `exact-native-lua-demand-reuse-lifecycle`、未过期，所属 run ID/head 相同。

| source-case 待填字段 | 实际 API 来源 |
| --- | --- |
| `artifact_id` | artifact `id` |
| `archive_bytes` | artifact `size_in_bytes` |
| `archive_sha256` | artifact `digest` 去除 `sha256:`，保留完整 64 位哈希 |
| `source_conclusion` | run `conclusion`；不预设 success |
| `run_attempt` | run `run_attempt` |

五项完整后才将模板设为 `frozen:true`。保留既定身份和 12 GiB／100000 成员／1 GiB 余量边界。冻结文件位于 `tools/redis_compat/independent_evidence_audit/demand_reuse_harness/source-case.json`。

下载器的 `--source-case CASE --check-case` 仅做本地准入检查，不调用网络；工作流首先执行这一入口。未冻结或缺字段时不允许下载。reader、协议与原实验均不需要修改或重跑。

## 2. 隔离 job 的原件和交付位置

- 下载根：`$RUNNER_TEMP/demand-reuse-original/`；原 ZIP 为 `source.zip`，解包输入为 `unpacked/demand-reuse-evidence/`。`provenance.json`、`source-case.json`、`source-run.json`、`source-artifact.json`、`archive-members.jsonl` 保存完整来源链。
- 审计根：`$RUNNER_TEMP/independent-demand-reuse-audit/`。source／metrics 分别生成 `source/receipt.json`、`metrics/receipt.json` 及各自侧车；最终门为 `joint-receipt.json`。
- 三步的 stdout、stderr、exit 都是审计根中的兄弟文件，如 `source.stdout`、`source.stderr`、`source.exit`；不得预建 reader 要求不存在的 `source/`、`metrics/` 输出目录。
- workflow 的上传产物名为 `independent-demand-reuse-audit-${run_id}-${run_attempt}`，保留 30 天，包含审计根全部文件及上述小型下载来源文件；不重复上传原大 ZIP／完整解包数据。

## 3. 失败和 partial 保留

case、controls、Git、下载失败的原日志留存。下载／解包失败保留 `provenance.json`、已取得的原 API 元数据及不完整成员索引，不标记完整。下载成功后两个 reader 独立执行；一个失败不跳过另一个，各自原日志、退出码、receipt／traceback／已完成诊断均由 `always()` 上传。

joint 必须核两 reader 的实际成功 outcome、`verified` 收据及同一输入。只有完整 `complete-AA-AB` 或完整 `AA-quality-inconclusive` 可通过；partial 保留并非零退出，不能当作完整 AA 质量拒绝或性能采纳。原 workflow 的 API success 本身不证明完整 AA/AB。
