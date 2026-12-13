# 从一台干净的 Linux 主机复核

报告所列的实测限于 CNB pu5、iqu。不采用早先在本机 Docker 中尝试的验证或任何本机性能数字。分支哈希、CI 和实际 CNB 运行记录分别标识。早期 sq6、655 和其他实现留在前序目录中，不合并它们的绝对值。

## 只读出交付数据

在含本目录的仓库根执行。下例不限 CPU 编号。对每份元数据和压缩行检查原始文件的 SHA-256 和行数、完整轮次与固定工作量，生成逐轮表。命令返回失败应中止解读。J15 保留时钟地址，J18 保留内存映射与采样汇总，两者无计时。

```bash
set -eu
cd research/pr158-session-h-joint
sha256sum --quiet -c SHA256SUMS
root=$(mktemp -d)
for x in j10 j11 j12 j13 j14 j16 j17 j19 j20 j21 j22 j23 j24 j25 j26 j27 j28 j29 j30 j31 j32 j33 j34; do
    test -d "$x/raw" || continue
    python3 -B j9/review.py "$root/$x" "$x/raw"
done
python3 -B j33/check.py "$root/j33"
python3 -B j33/levels.py "$root/j33" >"$root/j33/levels.csv"
(cd j18/raw && tail -1 identity.txt | sha256sum --quiet -c -)
echo "$root"
```

- 每个 pairs.csv 中的 baseline、actual 各自独立取绝对中位。r1…r6 单位为 %，参考分母为对应轮的 reference。paired_pct 是这些变化的中位数。positive 数的是增大，CPU/延迟变大通常不利。aa_absdev 是本组固定对照及其同 ELF 别名逐轮比值变化的绝对值中位数，不是额外对照臂各自的误差界。screen 是启发式筛查，不能替代置信区间或完整资格。
- original/ 对应保留的 JSONL。吞吐为完成命令或驱动定义的组/秒。TCP 的 p50、p95、p99、p999 是整批往返 ns，cli 按客户端进程计，cpu 为服务进程 CPU ns/命令。嵌入式计整个驱动进程的 CPU，命令接口延迟窗为 16 笔，原生直接操作为 64 组。rss、pss、anon 为 KiB。server_sched、client_sched 记录线程调度累计变化，不是物理机 steal。不能将并行线程累计等待量与延迟分位点相加。没有把不同配额、负载或两台机器的轮次互配。
- *.json 清单的 receipts 中有发布产物 SHA-256、构建标识、实际 src/crates/Cargo.lock 三元组、编译与验证摘录。events 见 [J9](../j9/README.md)。计数和调用栈使用单独进程，不为这些进程签署性能资格。汇总仅选关键结果，所有不利轮次均可由原始数据恢复。

## 复现实际构建

需要 Git 完整克隆，先取 H 工程分支、证据分支、PR head、main 及脚本指定的历史提交，核对对象可读。Rust 1.100.0、Cargo、git、tar、binutils、Python 3、taskset、C 编译与链接工具、已有依赖缓存。按被测 Linux 的实际 CPU 拓扑调整亲和性，变更后须另记身份。不要在共享目标目录执行。两组步骤各自以独立空路径开始，后续复用同机的实物，不并发执行计时。

```bash
set -eu
tools=research/pr158-session-h-joint
p=$(mktemp -d)/pu5
bash "$tools/j10/replay.sh" pu5 "$p"
for x in j11 j12 j14 j15 j16 j20; do bash "$tools/$x/replay.sh" "$p"; done
bash "$tools/j22/replay.sh" "$p" pu5
bash "$tools/j24/replay.sh" "$p"
bash "$tools/j25/replay.sh" "$p" pu5
bash "$tools/j26/replay.sh" "$p"
bash "$tools/j28/replay.sh" "$p" pu5
bash "$tools/j29/replay.sh" "$p" pu5
bash "$tools/j33/replay.sh" "$p" pu5 anchor
bash "$tools/j33/replay.sh" "$p" pu5 local
```

```bash
set -eu
tools=research/pr158-session-h-joint
q=$(mktemp -d)/iqu
bash "$tools/j10/replay.sh" iqu "$q"
for x in j13 j17 j18 j19 j21; do bash "$tools/$x/replay.sh" "$q"; done
(cd "$q/fold" && bash "$OLDPWD/$tools/j21/interleave.sh")
bash "$tools/j22/replay.sh" "$q" iqu
bash "$tools/j23/replay.sh" "$q"
bash "$tools/j25/replay.sh" "$q" iqu
bash "$tools/j24/replay-iqu.sh" "$q"
bash "$tools/j27/replay.sh" "$q"
bash "$tools/j28/replay.sh" "$q" iqu
bash "$tools/j29/replay.sh" "$q" iqu
for n in 30 31 32; do bash "$tools/j$n/replay.sh" "$q"; done
bash "$tools/j33/replay.sh" "$q" iqu anchor
bash "$tools/j34/replay.sh" "$q"
bash "$tools/j33/replay.sh" "$q" iqu local
```

J17 将两个大型构建串行，实测时在依赖构建后暂停了其中一路 Cargo，到前一服务产物就绪时再继续。没有在编译期间测量。J10–J34 的重放脚本用于按原步骤生成新样本。保留的原始数据校验与重新构建是两项不同的验证。不要把历史 ELF 身份赋给新输出。J29–J34 的 short 改为按固定间隔抽样单笔公开 API。读取各组脚本的实际计时边界。J33 的 levels 单独生成 levels.csv，比较 100 个常驻键、不同分片数的总量与单字段查询。对应实际程序 f20c5f22 从 3484d69a 开始构建。实测使用相同 Git 子树按路径传输，重放重新生成压缩包，封装字节可能不同，校验解包后的 Git 子树。

J20 的 queue-before.json 是开始前的 CPU 排队控制，在另外的部署上先核对 stage.sh 中的亲和性。J19 沿用 J16 的生成器，在 iqu 上只运行 TCP 面板。保存的窗口无需重新构建或重新压测即可检查。

J22 的诊断脚本和被测二进制分别构建。原始 shadow 首轮及 loadcheck 与编译重叠，concurrent-shadow 和 loadcheck 只供交叉核对。最终 shadow 与分开读时钟的 tick 在计时窗外单独运行。测试副本、时序脚本和原始发布二进制分开标识。

J33 在各自的原目录重用已核验的程序，按 Git 子树和实际文件 SHA-256 对照。重算时在 H 证据目录执行以下命令。J33 的汇总读取 J33 自己的 raw，不需要重新运行计时。

```bash
python3 -B j9/review.py checked-j33 j33/raw
python3 -B j33/check.py checked-j33
python3 -B j33/levels.py checked-j33 >checked-j33/levels.csv
```

J35 的增量构建及检测脚本预先固定，复用同一 J33，iqu 上的诊断还依赖 J27 的 libsample.so 和 samples.py，仅在该 CNB 内对试验进程采样。运行 bash "$tools/j35/replay.sh" "$q" iqu，另一环境传 pu5。实际性能和采用范围仅以后续有验证收据的记录为准。

J35、J36、J37 各目录有原始凭据。无需重新计时即可复算。先回到 research/pr158-session-h-joint，Python 3.11+。

```bash
for n in 35 36 37; do
  python3 -B j9/review.py "checked-j$n" "j$n/raw"
  python3 -B "j$n/check.py" "checked-j$n"
done
```

每个 checked-jN 中的 original 保留按输入文件名还原的数据，pairs.csv 给出六轮逐对变化、A/A 和筛查项。J35 的父环境准备见 J33。要重新执行 J36/J37，使用已经完成 J27、J33–J35 的 iqu 目录，依次运行 bash "$tools/j36/replay.sh" "$q" 和 bash "$tools/j37/replay.sh" "$q"。历史实际在同一 CNB 上分步执行，汇总脚本仅作重放入口，未把从空目录再跑一遍当作另一份计时证据。

## J39–J46 复算

使用同一目录，原始压缩包只包含测量行和程序收据，SHA-256 不依赖大 ELF 随包传输。先核对文件，解封时会再次核对每组计数与记录摘要。Python 3.11+。命令写入当前目录的 checked-jN，建议在干净的临时副本执行。

```bash
set -euo pipefail
sha256sum --quiet -c SHA256SUMS
for n in 39 40 41 42 43 44 45 46;do
    python3 -B j9/review.py "checked-j$n" "j$n/raw"
    python3 -B "j$n/check.py" "checked-j$n"
done
python3 -B j44/view.py checked-j44
python3 -B j45/export.py checked-j45
python3 -B j45/leaves.py checked-j45
cp checked-j44/reading.csv checked-j45/
python3 -B j45/view.py checked-j45
```

checked-j44/reading.csv 计入观测者与停写后首个查询。checked-j45 含 absolute.csv、by-round.csv、versus-main.csv 与 leaves.csv。各表百分比保留原方向，负数表示该项实际下降。P99 的时间单位随驱动不同，按表头与面板口径区分，不把 16 笔总时间换算成单命令分位数。J43 和 J46 长面板按完整连接计，J44 长面板按一次插入和一次移出计。对照表中的组号与真实哈希在各节列明。

重新计时需要先按 J33、J35 构建各主机的前置目录及依赖，严格隔离同机编译和测量。对照脚本使用旧名称，父目录变量与已注明的 `pu5` / `iqu` 不是通用 CPU 配置。J39–J43 用各自 replay.sh 和说明，J43 的 iqu 复核只复制 build.sh、change.py、limits.rs、traits.sh、churn.py、iq.md、confirm.sh 到原 J39 同级新目录 bind43 并执行 `bash confirm.sh && echo 0 >rc`。J44 只在 pu5 执行 `bash j44/replay.sh "$root"`。J45 依次对两个各自的原目录执行 `bash j45/replay.sh "$root" "$host"`，依赖 J40 和各自已核对的 PR 默认 release。J46 在相应 J43 目录就绪后先在 pu5 运行 `bash j46/replay.sh "$root" pu5`，控制通过再于 iqu 执行 `bash j46/replay.sh "$root" iqu`。分别保留功能与计时证据。不同机器间不要套用 ELF 或相对主线的绝对值。

J31 旧组 owner-iqu 在增加 J38 时被误归入新组，已将 J38 限定为实际存在的 owner-pu5，并重新按 J31 的 local/self 实物复核。J43 另用 binding 前缀，避免名称重合。原始窗口未重采。

J46 的 anchor / self 是同一个 H43 可执行文件，pr 是 J43 的原 PR 文件，local 为冷关闭候选。leaves.csv 同时保留 local 对 H43、local 对 PR。两者的面板噪声都取自 H43 的别名配对，没有给原 PR 冒认 A/A。index.html 提供吞吐、进程 CPU、P99、PSS 和匿名 PSS 五种视图，网络旧数据与新增嵌入式命令不计入主线原生面板。
