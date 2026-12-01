# Codex：只补齐 #67 A2 最终制品交付

已完成研究；不要重跑实验，不修改生产采用结论，不合并 main。

## 已恢复与缺口

公共 A2 核心：`5729c1784b0f0784243f1eed4b6b7be11565305c`。被测本地 `7d7c39bd55708e81141c93fc29c9494973ffaa5e` 与它具有相同完整 tree。最终报告、60 项摘要、源码/故障/数值审计及三个完整归档均仍在原环境。

本会话正常 Git 推送因无凭据失败；仅用已授权 GitHub 插件固定小型文本。需要补齐整个最终证据树与三份完整归档的普通 Git 推送、远端文件 SHA-256 回读和 Draft PR/Issue 状态更新。不要复用旧二进制分片或把 Base64 放入评论。

## 精确恢复位置

- 原工作树：`/workspace/scratch/aa65c106dd42/nazo-state`
- 冻结 A2 工作树：`/workspace/scratch/aa65c106dd42/nazo-state-explicit`
- 本次交付工作树：`/workspace/scratch/22b76f2e11e1/nazo-state-a2-delivery`
- 三份归档目录：原工作树内 `research/optional-durability/artifacts/`
- 完整恢复分支：`recovery/67-a2-complete-20261201`，由本次恢复在本地固定，具体最终 SHA 和 bundle SHA 以 #67 最终恢复评论为准。
- 待完成的远端研究分支：`research/optional-durability-20261201`
- Draft PR 比较基线：`convergence/42-final-engine`（`af3f425c13d345e168eddb91dec60ee53baee237`）。

如果 Codex 不在同一环境，使用本次提供的 `nazo-state-67-a2-final.bundle` 和配套 JSON 收据；不要假定上述本地路径可跨环境访问。先正常取得远端研究分支，再验证并导入 bundle 中的完整恢复分支。bundle 只补充远端文本检查点之后的完整证据提交，不重新生成历史实验。

## 完成步骤

1. 核对本地完整恢复提交是远端文本检查点的后代，生产源文件与 A2 固定哈希一致。
2. 从完整恢复提交正常、非强制推送到 `research/optional-durability-20261201`；若远端又有新提交，先只读检查，禁止 force 覆盖。
3. 按 `ARTIFACTS.json` 核对三份完整归档的字节数与 SHA-256，从 GitHub 正常取回文件后再次核对；不重跑实验、不重复成员解压审计。
4. 原实验目录 `results/` 在证据归档里，非 Git 工作树中逐文件铺开；必要时按原 `REPRODUCE.md` 查看归档，保留来源和历史命令。不要把新路径改写进旧收据。
5. 用一个独立交付状态更新记录归档远端回读结果，并更新现有 Draft PR、#67 与 F/#42。保留原报告、历史恢复评论与未过验收项。

**采用结论固定：生产保留 af3f425，A2 只作为显式可选研究 API，S4/P2 组合未验证。**
