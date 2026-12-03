# 复现

生产树 a71b8e24aa00e77483b4b4c892ed1c61488ed436，布局候选 f5d46a75c7fd4b539ca04c73b1561e0b4638e403。包内 fixture 为本轮实际使用的直接驱动源文件和锁。全接口及持久化驱动取自 7696bc4665ee78a2dd6eca2987a3aa997176ee0c 的 research/global-cut/f4/bench/drivers。Rust 1.100.0，Linux x86_64，ThinLTO，单 codegen unit。所有引擎各用其编译默认哈希，Kevy 7.0.0，Memory 手动 reaper，普通读无期限。各主机 4 个调用者固定到四个不同的 guest core，配额八核。

## 重算统计

在此目录解压 `rounds.zip`，运行以下命令。CSV 来自完整的成功进程，摘要同时保留非优势轮次。

```sh
unzip rounds.zip
python3 summary.py
python3 holdout_results.py
python3 slots_results.py
python3 costs.py
```

layout 每机 80 进程，alloc 每机 168，holdout 每机 192，slots 每机 24，remove 每机 16，persist 每机 32，总计 1,536 个短进程。吞吐与尾部各取独立进程。结构体移出每进程仅 65,536 笔，既有门槛不报 P99.9。每项的完整配置、种子、顺序与验证在相应 runner 内。环境 id 标记三个容器，不证明物理机器互斥。实际 ELF 的 SHA-256 及 Build ID 见 identities.txt；独立重建可能包含不同调试路径。

## 构建

在 Linux 克隆仓库，从证据分支取出本目录。另准备下列输入。repo 和 evidence 变量取这两个目录的绝对路径。根目录选择一个空目录；若要直接复用 runner 中冻结的辅助路径，使用本次 /tmp/nazo-memory-cost-03。执行前在容器内预取 Cargo.lock 的依赖，脚本默认离线编译。

```sh
mkdir -p "$root"
git -C "$repo" archive -o "$root/base.tar" a71b8e24 src crates Cargo.lock Cargo.toml rust-toolchain.toml README.md
python3 "$evidence/build.py" "$root" "$root/base.tar" "$evidence/fixture"
git -C "$repo" archive 7696bc46 research/global-cut/f4/bench/drivers | tar -x -C "$root"
python3 "$evidence/fullbuild.py" "$root" "$root/research/global-cut/f4/bench/drivers/harness"
cp "$evidence/slots.rs" "$root/"
python3 "$evidence/slotbuild.py" "$root"
python3 "$evidence/remove_control.py" "$root"
```

build.py 生成三个独立生产源码副本，构建 ELF 后才用临时测试记录几何，并复原源码。几何以 Record<[u8;16],Vec<u8>> 实例验证。复验用的 fullbuild.py 使用生产、split 两个源码。对 split 还执行了 `cargo test --release --workspace --locked --all-features`，需要把生产 tests、examples、docs、acceptance 放回检出目录（release 测试输出见 tests.log）。

run.py 的 alloc 对照复用上一轮实际 ELF，0js/78t/bad 三台的 /tmp/nazo-memory-check-v2/off 及 /tmp/nazo-codec-01/life/selected-memory 的完整身份在 *-alloc-ids.json。相应源码分别为 fixture 和 #106 的 byte-write/selected.patch 应用后使用 bench/drivers/harness 的 panel；二者的性能数据分开。脚本有既有 ELF 身份检查。若从新路径重建，记录新 ELF 后另列，不宣称相同二进制。mimalloc 由 Debian libmimalloc3=3.0.1+ds-2.1 的包提取，不安装到系统。包 SHA-256 为 053687d089388e73e0a34035e1248a098cb000c5c25891f7c15d8445843ed049。

persist_build.sh 原环境的 /tmp/nazo-codec-01 下有 bench.rs、build.py 和字节适配器。包内 persist-driver 归档了这四个实际源文件。若在空容器上重放，可按原路径布置这些文件。在 root 运行 sh persist_build.sh。

## 三机配对

将相同测量 ELF、libmimalloc.so.3.0 和 Python runner 复制到每台的 root。各 runner 从 /tmp/nazo-memory-check-v2/HOST.jsonl 第一行读取本轮沿用的四个 CPU 编号。在其他环境，先从当前 affinity 选取四个不同的物理包/core_id 组合，并将形如 {"pin":"0,1,2,3"} 的一行写到这个位置，记录实际 CPU 列表。实际原始 affinity 见 pins.json。每台依次执行以下各组，等前一组结束再运行下一组。HOST 为 0js、78t、bad 中该机对应值。

```sh
python3 run.py "$HOST" alloc
python3 run.py "$HOST" layout
python3 holdout.py "$HOST"
python3 slotpanel.py "$HOST"
python3 persist.py "$HOST"
python3 remove_panel.py "$HOST"
```

在运行目录内保留输出。各组以排他创建打开文件，复测须使用新的结果目录。
