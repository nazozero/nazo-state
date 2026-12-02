# 从现有原件重算最终交付

需要可读 nazo-state 仓库的 Git、Python 3.11+ 和 zstd。以下命令使用包含本交付及 U、V 原有分支的克隆。在包含本文件的目录内执行；只读取既有对象，不运行基准程序。

```sh
repo=$(git rev-parse --show-toplevel)
candidate=ce9613752e4dcde5eaca050302e612e53300a7e2
u=9741ef6e76ea11ce9f7c009bc44e500a621c0aaf
v=a0800737975af809189f9620e4658f8a5fffaacc
work=$(mktemp -d)
git -C "$repo" rev-parse "$candidate^{tree}"
git -C "$repo" cat-file -e "$u^{commit}"
git -C "$repo" cat-file -e "$v^{commit}"
sha256sum -c SHA256SUMS
python3 -B replay_from_git.py "$repo" "$work/replay"
git -C "$repo" show "$u:research/51-frozen/tools/stock_summary.py" > "$work/stock_summary.py"
git -C "$repo" show "$u:research/51-frozen/tools/archive_suite.py" > "$work/archive_suite.py"
python3 -B export_stock.py "$work/replay" "$work/stock_summary.py" "$work/archive_suite.py" "$work/stock"
diff -qr stock/ "$work/stock/"
```

候选源码 tree 为 `fe2861e3d4b7f3bc3c40deecf1aa9a2a5d17338b`。重放用原 V 的 251 成员归档与原 U 的四份 observer 原件，核验八个注册计划、各 ID 和原件散列，六个 V 派生文件应逐字节相同。再以原 U 导出器生成过程及配对表，补出原始分角色与进程分母，按每个正式套件重新封包至临时目录后调用 V 的 archive_check、process_crosscheck 和 u_crosscheck。预期 1,274 个 ID、26,324 个字段、32 个 observer 阶段、28 个单轮配对值，三类交叉检查均无差异。七份重新分组的临时归档复核后删除；原始档由固定 SHA 引用。

[原始计划和旧工具](https://github.com/nazozero/nazo-state/tree/9741ef6e76ea11ce9f7c009bc44e500a621c0aaf/research/51-frozen) · [V 的原件和核查工具](https://github.com/nazozero/nazo-state/tree/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/performance/stock) · [七项指标的归档和复算命令](METRICS.md) · [Actions 逐件身份](actions-evidence.json) · [宿主路径实查](original-environment.json)
