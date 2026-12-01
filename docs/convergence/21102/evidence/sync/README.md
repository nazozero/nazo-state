# ext4 同步提交

每组包括旧动态、新动态、同一新 ELF 的静态双键事务。六轮完整覆盖三臂全排列。进程内顺序提交 2,048 条真实同步事务，预置、重开、校验及文件复制均在计时外。每个进程独立读取全部 4,096 个键，关闭再重开并再次检查。种子相同，每种负载的 18 个 WAL 文件均有 2,049 个完整帧且 SHA-256 各自相同。替换/删除的完整原始样本、进程计数及各臂身份在 raw.tar.xz。summary.json 的 ratios 字段保留六对原值。P99 使用进程内最近秩。Sync 每臂观察数只有 2,048，未计算 P99.9。

| 分子 / 分母 | 负载 | 吞吐 | CPU/op | 分配数/操作 | P95 | P99 | 末态 RSS | 末态 PSS |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 新动态 / 旧动态 | 替换 | 1.0005 | 0.9708 | 8 → 4 | 0.9953 | 0.9557 | 0.9951 | 0.9920 |
| 新动态 / 同 ELF 静态 | 替换 | 1.1165 | 0.9030 | 4 → 4 | 0.8682 | 0.7053 | 1.0025 | 1.0057 |
| 新动态 / 旧动态 | 删除 | 0.9623 | 1.0672 | 7 → 5 | 1.1034 | 0.9447 | 1.0025 | 1.0042 |
| 新动态 / 同 ELF 静态 | 删除 | 0.9953 | 1.0774 | 5 → 5 | 0.9843 | 1.0287 | 1.0076 | 1.0104 |

相同负载的每条替换另有一次 realloc，删除均为零。吞吐与 CPU/op 分别按经过时间与进程 CPU 时钟计算，计入每次调用的输入、逐笔时钟及观察器。共享协作锁的范围为一整个三臂组；物理宿主独占及祖先配额未验证。独立成功 fdatasync 收据覆盖替换、删除各自的静态和动态模式，均为 32/32。旧 ELF 与 21001 已发布的哈希相符，未使用任何旧测量。

从本目录离线复核，或用父目录 build.sh 从各源码独立构建并复现。该脚本要求构建目录及 target 不存在，运行时需安装锁定的 Rust 工具链、依赖缓存、Linux taskset 和 GNU 工具。构建脚本默认 CPU 4；配对默认 CPU 6，两者应选本机允许的 CPU。

```sh
scratch=$(mktemp -d)
tar -xJf raw.tar.xz -C "$scratch"
python3 pairs.py verify "$scratch/sync-out"
cmp summary.json "$scratch/sync-out/summary.json"
cmp plan.json "$scratch/sync-out/plan.json"

base=c0e4b1f21f1eb214c9b0a956e886fdca0f468d61
new=cded33234dc02859ab15c728389f0b848d85e120
../build.sh "$repo" "$base" "$scratch/base" "$scratch/base-target"
../build.sh "$repo" "$new" "$scratch/new" "$scratch/new-target"
python3 pairs.py run "$scratch/replay" --candidate "$new" --old "$scratch/base/sync_cost" --new "$scratch/new/sync_cost" --ext4 "$ext4dir"
python3 transitions.py "$scratch/new/sync_cost" "$ext4dir" "$scratch/fdatasync.json"
```
