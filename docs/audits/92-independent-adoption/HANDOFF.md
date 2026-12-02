# #92 独立审计交接

**专项状态：独立审计结案，等待产品所有者裁决。** 签署人是本轮未参与实现的独立审计会话（ChatGPT）。可采用对象只限 Draft #92 的 `1c61ec1d114f88221fb79abda2dbc058ca0b823b`。源码与既有控制支持实例级可靠性分离、completed 屏障及换代的限定正确性。阶段采用为条件性支持。本交付只含报告与交接。[完整签署与证据](REPORT.md) · [Draft #92](https://github.com/nazozero/nazo-state/pull/92)

## 所有者需要裁决的事项

| 事项 | 本次签署的边界 |
|---|---|
| 启用范围 | 默认 Memory；服务仅提供目录时沿用 Sync；Write 显式启用。Write 成功表示整帧写入 OS 后发布，业务需要稳定前缀时主动同步或 checkpoint。 |
| 错误措辞 | DOC-1 修复通过。另有一句关于 checkpoint 失败的概括过宽。可对外承诺 journal I/O 失败使句柄失效；准备阶段编码或期限换算出错，不会单独使原本健康的句柄失效。以此边界使用并披露。 |
| 性能风险 | 保留 F 的 Memory 短窗吞吐 −10.3%、CPU/op +24.6%、P99.9 +46.0%，以及 U 的四调用者 Sync 单轮 P99.9 +66.7%。补充排序反转、定向中位通过，均不足以授予全面非回归。 |
| 运维与恢复 | 接受未同步 Write 后缀损失、无 ACK 的整帧可能恢复、完整坏尾可致拒开、全分片维护停顿和服务 inline 阻塞。保留 G3、可信时钟、全量有效值驻留、跨实例依赖、物理掉电和长期资源上界限制。 |
| 决定 | 所有者可以在这些范围内采用里程碑，也可以保留现有生产基线。全面等价竞品领先及替代资格仍缺。合并、发布及 GitHub PR 状态均由所有者另行决定。 |

## 快速复核

在已含下列 Git 对象的仓库中运行。预期直接父为 `3c439011f05ada6fac7a11abcede1ac4f17c712d`，最终 tree 为 `42b99eb40760f839e9ad515b508fb7f29e345b5e`。清单应有六个差异文件。两次剔除 Rustdoc 后的摘要均为 `c4cd38117284e8a8512de73f114daa1ca4f732363824cc0bc121819dc790d648`。

```sh
candidate=1c61ec1d114f88221fb79abda2dbc058ca0b823b
parent=3c439011f05ada6fac7a11abcede1ac4f17c712d
git show -s --format='%H %P %T' "$candidate"
git diff --name-status "$parent" "$candidate"
git diff "$parent" "$candidate" -- src/durable.rs
for revision in "$parent" "$candidate"
do
  git show "$revision:src/durable.rs" | sed '/^[[:space:]]*\/\/\//d' | sha256sum
done
git show "$candidate:Cargo.lock" | sha256sum
```

按[生产源码](https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/src/commit.rs#L40-L125)核对捕获和 journal 所有权；在[交错事件](https://github.com/nazozero/nazo-state/blob/fe836dc19fd18530ec070e8b8954ff755b4ee3fa/research/reliability-acceptance-92/results/controls.json)查 `fixed-completed-prefix` 的两次 capture 和 `checkpoint-before-barrier` 的 inode；在 [U 逐轮数据](https://github.com/nazozero/nazo-state/blob/6fe11ad23aa1f4e358505d96da06a9dda0416ab2/research/u21502/evidence/summary.json)按同轮配对后取中位。无需重跑性能矩阵。
