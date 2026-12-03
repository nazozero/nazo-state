# 重算与重放

完整接口对照读取 holdout.csv，反复装载与移出读取 cycles.csv，逐进程输入及输出在 rounds.zip。分配器用于整个进程，两家使用相同版本。没有修改 #107 分支。

## 重算表格

在本目录的临时副本执行，Python 3 仅需标准库。

```sh
sha256sum -c SHA256SUMS
unzip rounds.zip
python3 report_screen.py
python3 reduce.py
python3 sumarch.py
python3 suminline.py
python3 sumtouch.py
python3 invcycles_summary.py
python3 -c "from sumcombo import report; report('combine',432); report('tier',192); report('inv',192); report('tbb',192); report('typed',384)"
```

39 份 JSONL 包含 7,152 个成功的测量进程，不同驱动、计时方式和对照分别汇总。对用户三项业务的部署裁决来自 alloc_holdout.py 的四轮配对，每台 256 个进程，其中包括其余五项业务与独立计时。胜数比较同容器、同轮次、同条件的两个引擎。cycles 是每进程 12 次装载、消费及销毁后核账的独立控制。

## 在 Linux 重建

生产候选 f5d46a75c7fd4b539ca04c73b1561e0b4638e403。准备 Rust 1.100.0、x86_64 Linux、冻结 Cargo.lock 的本地依赖。按[前序复现](../memory-shard-spacing/REPLAY.md)的 build.py、fullbuild.py 步骤在 /tmp/nazo-memory-cost-03 生成 split、split-panel-src 和 split-panel。直接驱动源文件及两份 Cargo 配置见[前序 fixture](../memory-shard-spacing/fixture)，完整业务驱动取自 7696bc4665ee78a2dd6eca2987a3aa997176ee0c。先比对 identities.txt 的 ELF 散列，重建身份单独记录。CPU 编号取[原记录](../memory-shard-spacing/pins.json)，按前序说明写入 /tmp/nazo-memory-check-v2/HOST.jsonl；其他主机按实际 affinity 重新选择四个不同 guest core 并记录。x86-64-v3 对照要求对应指令集。

以下脚本假定本轮脚本及 Rust/C 驱动已经复制到空目录 /tmp/nazo-final-three-01。同目录 libtc.so 是 Debian gperftools 2.16 的 libtcmalloc_minimal.so.4.5.18。tbblib 目录存放 libtbbmalloc2 的实际库与 SONAME 符号链接。对照还读取系统 /lib/x86_64-linux-gnu/libjemalloc.so.2。包与实际 ELF 见 [identities.txt](identities.txt)。只复核三项目标的标准对照，仅需要前序 split-panel、libtc.so、CPU 编号文件和 alloc_holdout.py。

```sh
cd /tmp/nazo-final-three-01
for script in build hash_probe prefix_build cycles_build hold_build tier_build word_build v3build typed_build inline_build touch_build inverse_build hash_checks_build allocator_checks; do
    python3 "$script.py" "$PWD" || exit 1
done
```

按 identities.txt 核对同一次构建的测量 ELF，再分发到三台相同路径。远程每台独立串行执行；HOST 为 0js、78t 或 bad。重新执行须使用空的结果位置，runner 拒绝覆盖已有轮次。仅重放主比较执行 python3 alloc_holdout.py "$HOST" 即可。

```sh
for script in screen alloc_holdout hash_runs cycle_runs paired tier_runs arch_runs end_runs typed_runs inline_runs inverse_runs; do
    python3 "$script.py" "$HOST" || exit 1
done
```

源码探针不加入生产依赖。invalid-v3-ids.txt 记录曾出现相同 ELF 的无效构建；这些二进制未参与测量，v3build.py 使用单独目标目录并断言三个 ELF 互异。prepare-asm.txt 为实测 ELF 的局部反汇编。geometry.txt 记录诊断类型布局。
