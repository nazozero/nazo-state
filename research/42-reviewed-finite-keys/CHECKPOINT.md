# #42 有限键事务研究 Checkpoint

正确性候选 [46ddc7ba](https://github.com/nazozero/nazo-state/commit/46ddc7ba67f33c03ac85a4b2b96e7930ac35e6b7) 已进入 [PR #72](https://github.com/nazozero/nazo-state/pull/72)。目标分支为 af3f425 的 convergence/42-final-engine。归档顶层引擎与此候选一致。本轮已收敛，共完成 120 个新增性能进程（76 个公开 API 进程、36 个固定工作量进程、8 个四引擎参照进程）。性能变体保留为研究候选；PR #72 仅纳入错误修正，生产基线仍为 af3f425。

| 用途 | 可检出的源码提交 |
|---|---|
| A，生产基线 | [af3f425](https://github.com/nazozero/nazo-state/commit/af3f425c13d345e168eddb91dec60ee53baee237) |
| B，正确性候选 | [46ddc7ba](https://github.com/nazozero/nazo-state/commit/46ddc7ba67f33c03ac85a4b2b96e7930ac35e6b7) |
| D，直接映射和错误修正 | [efba12bc](https://github.com/nazozero/nazo-state/commit/efba12bce896751bc88522762f1aabe993a9c223) |
| L，惰性事务时钟和错误修正 | [1ce16608](https://github.com/nazozero/nazo-state/commit/1ce166089ead6cdcde7a80bdd0abf0b9b9e73295) |
| DL，二者组合和错误修正 | [690f380c](https://github.com/nazozero/nazo-state/commit/690f380cfc70f87513c57ef692faec823ac14e9a) |

D、L 的共同父提交是 f65cb176。DL 的两个父提交是 D 和 L，研究源码固定在 research/42-direct-lazy-sources。B 添加了 cfg(test) 回归；B 和 f65cb176 的开环、闭环驱动分别具有相同 .text，实际测试选择 B 的完整 ELF。参见 [完整结果](REPORT.zh-CN.md)、[继承证据](heritage-receipt.json) 和 [源码身份](prepare-receipt.json)。

从这份归档目录运行以下命令。复现实验须使用锁定的依赖，输出放在仓库外；跨主机重编的完整 ELF 哈希可能随绝对路径和环境改变。所有已归档文件均为文本。

```bash
export REPO=$(git rev-parse --show-toplevel)
export WORK=$(mktemp -d)
sha256sum -c SHA256SUMS
python3 build.py --repo "$REPO" --work "$WORK" --reviewed
bash check-variants.sh "$WORK"
bash review/reproduce.sh "$REPO" "$WORK/rejection"
python3 panel/run.py --elf-dir "$WORK/elf" --out "$WORK/panel" --raw "$WORK/raw" --cpus 0,1,2,3
python3 panel/check.py "$WORK/panel" "$WORK/raw"
python3 independent-panel.py panel/results "$WORK/recalculated.json"
```

已经发布的结果可直接从 CSV 复算；重建和重新运行适用于需要新的独立证据时。开放负载使用明确绑核，请选择实际获准的四个 CPU。大体积的 ELF、WAL 和完整原始 stdout 保留在运行环境，Git 中固定了源码、参数、每进程指标和 SHA-256。

附加固定工作量的编译、六种排列和逐进程复算见 [fixed/README.md](fixed/README.md)。正式结果、制品清单与源码均为小文本。第一个证据检查点已固定在 [dcc9f377](https://github.com/nazozero/nazo-state/commit/dcc9f3775c83cb5acad5718f69ae9b7270d40400)。
