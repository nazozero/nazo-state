# U 21502 复核与定向复现

在 U 证据提交独立检出后，从仓库根目录执行首组命令即可核验既有结果。Python 3 使用标准库。此步骤不会运行引擎工作负载。

```sh
cd research/u21502
sha256sum -c SHA256SUMS
python3 summarize.py evidence /tmp/u21502-summary.json
cmp evidence/summary.json /tmp/u21502-summary.json
python3 check_controls.py evidence
unzip -l evidence/primary-raw.zip
unzip -l evidence/long-raw.zip
unzip -p evidence/source-raw.zip source-audit.json | python3 -m json.tool --no-ensure-ascii
```

| 原件 | 内容及来源 |
|---|---|
| evidence/primary-raw.zip | Actions 46854359287，artifact 15591821135，SHA-256 `6f37e85b32d8d2f411ed10e1256aaa3f991c4b2c2f0dd64904691bb830d033b5`。主面板计划、逐次启动、56 份终态、来源身份、同步 FD 跟踪。 |
| evidence/long-raw.zip | Actions 46855158213，artifact 15590373637，SHA-256 `52c9cceb2a1a52e755becdc37c453a8fb69bda5e9770345e2095d6632ead93e2`。另一个作业，长窗 12 份终态。 |
| evidence/source-raw.zip | Actions 46856572477，artifact 15590178974，SHA-256 `70a12e3c3ac3f9eb01ebea503cffbf3e60b9b2663ef607cec53f82ed540080cd`。已认证的原归档与最终源码差异、代码段及 CI 收据摘要。 |
| evidence/local | 三个检出、两份依赖锁、源码清单；6+6 个无注入成本进程、6 个原生及 4 个服务受控观测、两次维护系统调用；核对驱动、服务、注入器及编译器身份。 |
| evidence/distribution | 两个 P50 诊断 ELF 的 SHA-256、构建参数、原探针与记录驱动的源码 SHA、九份 gzip CSV 频数直方图、逐进程分位与原始有序 u64 向量 SHA-256。每条直方图都可无损还原该进程的排序样本。 |
| evidence/summary.json | 同轮 B/A 的全部数值、中位/范围、不利轮及越门轮（从 0 编号）。另含 Write 七指标、全阶段成本和 P50 见证。 |

原资产在未发布的 Draft release 中，需要有该仓库草稿读取权的账号。直接按资产 ID 获取后核验。下面的目录彼此隔离；工作树指向报告中的冻结版本。在新的临时目录执行，不覆盖现有证据树或测量目录。磁盘应容纳构建产物和独立临时 WAL。

```sh
repo=$(git rev-parse --show-toplevel)
u="$repo/research/u21502"
tmp=$(mktemp -d)
git -C "$repo" worktree add --detach "$tmp/author" 3c439011f05ada6fac7a11abcede1ac4f17c712d
git -C "$repo" worktree add --detach "$tmp/baseline" 5498d2ee9c779de99644a19342225681ce82d7e4
git -C "$repo" worktree add --detach "$tmp/candidate" ce422b49ea39d3f22c20fde72a5d0488d942d4a6
gh api -H 'Accept: application/octet-stream' repos/nazozero/nazo-state/releases/assets/821485873 > "$tmp/original.tgz"
gh api -H 'Accept: application/octet-stream' repos/nazozero/nazo-state/releases/assets/821556653 > "$tmp/ci.zip"
python3 "$u/source_audit.py" "$tmp/baseline" "$tmp/candidate" "$tmp/original.tgz" "$tmp/ci.zip" "$tmp/source-audit"
cp -R "$tmp/author/research/write-contract" "$tmp/author-report"
python3 "$tmp/author-report/analyze.py"
cmp "$tmp/author-report/results/summary.json" "$tmp/author/research/write-contract/results/summary.json"
cmp "$tmp/author-report/TABLES.md" "$tmp/author/research/write-contract/TABLES.md"
```

以下是实测入口，为有意独立复现实验而保留。主面板与长窗分别在各自作业内串行，使用 SHA 校验后的归档 ELF。Linux /proc 与 strace 须可用。每次使用新的输出目录。

```sh
python3 "$u/panel.py" "$tmp/author" "$tmp/original.tgz" "$tmp/ci.zip" "$tmp/main-results"
python3 "$u/panel.py" "$tmp/author" "$tmp/original.tgz" "$tmp/ci.zip" "$tmp/long-results" memory-long
```

本地受控实验使用 rustc/cargo 1.100.0（rustc 0ef1bc386059596dada8fb65b50425aab2ea637a）、Linux/ext4、C 编译器、Python 3。使用已安装的固定工具链；源码路径、链接器和调试段能影响重建文件哈希，重新运行应登记实际 ELF 和设备身份。

```sh
export RUSTUP_TOOLCHAIN=1.100.0
rustc -vV
python3 "$u/build_controls.py" "$tmp/candidate" "$tmp/build"
python3 -B "$u/progress.py" "$tmp/build/native" "$tmp/build/target/release/nazo-state-server" "$tmp/build/hold.so" "$tmp/candidate" "$tmp/control-results"
for mode in before direct; do
    mkdir "$tmp/trace-$mode"
    LD_PRELOAD="$tmp/build/observe.so" "$tmp/build/native" "$tmp/trace-$mode" "$mode" > "$tmp/$mode.out" 2> "$tmp/$mode.trace"
done
python3 "$u/distribution.py" "$tmp/candidate" "$tmp/baseline" "$tmp/distribution-work" "$tmp/distribution-results"
```

保持主性能进程、分配插桩、系统调用跟踪和显式持有同步的控制进程分开。每个重新执行的结果都有自己的进程、宿主和实际 ELF 身份；九个直方图的 P50 只能复算到各自的进程。
