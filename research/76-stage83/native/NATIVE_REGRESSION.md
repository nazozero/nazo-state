# 原生历史基线回退单元

同轮配对比为 ce961375 / af3f425。下表列出触及 criteria.json 中位线的指标。其他完整指标、每轮比值和绝对值在 native-summary.json。

| 单元及 pass | 指标 | 配对中位数（范围） | 有利轮次 |
|---|---|---:|---:|
| Memory / 64B 命中 / 1调用者 / 延迟 | P95 | 1.111×（0.333–2.329） | 1/5 |
| Memory / 64B 覆盖 / 4调用者 / 延迟 | 写 P99.9 | 1.107×（1.037–1.119） | 0/5 |
| Memory / 64B TTL 命中 / 1调用者 / 延迟 | 读 P99、P99.9 | 1.182×（0.941–1.500）、1.137×（0.960–1.273） | 各 1/5 |
| Sync / 4KiB 覆盖 / 4调用者 / 无逐笔计时 | CPU/op | 1.101×（1.071–1.217） | 0/5 |

4 KiB Sync CPU/op 的各臂绝对中位数为候选 36.782 μs、af3f425 33.537 μs、Kevy 47.806 μs。同一单元候选的吞吐低于 Kevy（配对 0.636×），延迟 pass 的 P95/P99 较高（1.393×/1.192×）。写入和干净重开结果均正确。每进程 3904–6144 个计时写样本，P99.9 缺样本。该环境的结果只覆盖成功同步和干净重开。

单调用者命中绝对吞吐有大幅跨进程波动。五组配对全部保留，其 P95 警报表现不稳定。覆盖和 TTL 的尾部状态不能直接证明热路径指令成本。源码审查显示普通 Memory 的单键读写方法体不变。原生 Sync 编译不启用 fixed-clock，DurableStore 把原有墙钟与单调钟采样提到 times()，错误清理有 guard 释放顺序变化。本面板没有分离这些源码与编译布局因素，保留实测回退并将原因留为未知。

以下命令从已复现构建的 plan 中取最小 5 对，`15 throughput` 对应上表 Sync 单元。依次替换为 0 latency、6 latency、7 latency 可单独复验其他门槛。它只更改运行 ID 和新数据目录，源码、ELF、CPU、时间、种子和原配对顺序均绑定原计划。

~~~sh
python3 - 15 throughput "$PWD/repro-sync-cpu-01" <<'PY'
import json
from pathlib import Path
import sys
from stage_native import root, active, sha, run
cell, phase, directory = int(sys.argv[1]), sys.argv[2], Path(sys.argv[3])
reference = root/'native-stage83/plan.json'
plan = json.loads(reference.read_text())
rows=[]
for old in plan['rows']:
    if old['cell'] != cell or old['pass_name'] != phase or old['arm'] == 'kevy-7.0.0':
        continue
    row=dict(old,id='repro-'+old['id'],argv=old['argv'][:])
    dst=directory/'runs'/row['id']
    row['directory']=str(dst)
    row['argv'][row['argv'].index('--directory')+1]=str(dst/'data')
    rows.append(row)
assert len(rows)==10
directory.mkdir(exist_ok=False)
plan.update(rows=rows, created_environment=active.environment())
plan['policy']['reproduces_plan_sha256']=sha(reference)
active.save(directory/'plan.json',plan)
run(directory)
PY
~~~

