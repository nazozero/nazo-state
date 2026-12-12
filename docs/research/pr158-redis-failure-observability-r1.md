# Redis 对照失败：保留原命令的 stderr

PR #158 的 head `80b4742be2f9c97af632b66ea41bfe2097690a2f` 在 [run 48993044319](https://github.com/nazozero/nazo-state/actions/runs/48993044319) 的 compare job `150691766226` 实际失败。失败步骤是 `Check reply suppression across execution paths` 和 `Check PubSub patterns, transactions and Lua publication`；两次 Engine 作业通过不能替代此失败。该 head 的生产基底仍为 c721，未采用的研究候选不是本次失败的执行对象。

实际 artifact `16624763415` 为 5,375,966 B，完整 ZIP SHA256 `282c5b07609ede8b694a485b58b3b3db2b0196ca2138d673b80b1e5e5ad3bf68`。其中 client-replies.jsonl 为0字节，没有完整完成摘要；pubsub.jsonl 仅记录 Memory RESP2、Memory RESP3、Sync-group RESP2 三个配置，每个2,020 checks、0 differences。Sync-group RESP3没有完整候选结果。pubsub-observations.jsonl 为8,495,637 B，SHA256 `179a33aed6b48ea435221691919e9138de035d99a49775872e0289ce4721017a`。最后有 reference 脚本流程，不能据此推断 candidate 在哪条命令、何种异常上退出。matrix 单独写出的 failures.json=[] 也不是整个 CI 的通过证明。

这两条原 workflow 命令只把 stdout 送入 tee，Python 异常 stderr 没有进入 receipts。此提交只为每条原 Python 命令增加一个普通文件的 stderr 重定向，分别归档为 client-replies.stderr.log 和 pubsub.stderr.log。原 stdout tee、显式 bash -eo pipefail、参数、脚本、配置、测试顺序、超时、退出码及 always 上传整个 receipts 目录全部保留。没有忽略或重试失败，没有修改用例或产品，没有把未知异常说成环境抖动。

两条修改后的 shell 行通过 bash -n，仅验证语法，没有执行测试。去除两个明确的重定向后，整个 workflow 与80b树逐字相同；Git增量只含该workflow、本说明和完整source manifest。之后的实际 CI 仍需独立读取结果；增加错误归档并不修复或关闭当前协议正确性问题。
