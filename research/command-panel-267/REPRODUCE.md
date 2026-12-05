# 重建与复核

在空目录执行。完整分析仅需要 Python 3。解压 raw/*.jsonl.gz 可查看单条回复错误、每轮数据与种子。

```sh
python3 tables.py
sha256sum -c SHA256SUMS
```

## Linux 驱动与被测对象

采用 x86_64-unknown-linux-gnu、Rust 1.100.0。正式服务与客户端逻辑 CPU 集完全分开，布局选择、启动参数、可靠性配置和进程退出方式见 driver/common261.py。服务 ELF 哈希在 raw/*-environment.json，驱动哈希在 raw/*-elf.txt。被测服务与 #118 作者提交的同树服务 ELF 相同。重编译的路径、链接器及 build ID 可能不同，重新测试需固定实际新身份。

```sh
mkdir run && cd run
cp -R ../driver/. .
git clone https://github.com/nazozero/nazo-state test/base
git -C test/base checkout --detach a996432383603a565f1a05646d6f68b3fa25ce88
(cd test/base && python3 tools/source_manifest.py check)
export CARGO_TARGET_DIR="$PWD/target"
cargo +1.100.0 build --release --locked --manifest-path test/driver/Cargo.toml --bin iface --bin persist267
cp target/release/iface iface267
cp target/release/persist267 .
rustc +1.100.0 --edition=2024 -O meter.rs -o meter
sed '/^fn run()/,$d' meter.rs >hot_common.rs
rustc +1.100.0 --edition=2024 -O hot.rs -o hot
python3 prepare_life.py
rustc +1.100.0 --edition=2024 -O meter-life.rs -o meter-life
```

实测编译指定独立 linker 包装器，两个容器使用同一套 ELF。脚本读本目录下的竞品与应用二进制，精确文件名见 common261.py 的 progs。Garnet 使用配套 .NET 10 runtime。不要用系统里同名的其他程序代替。paced 使用 #118 已测的 ELF 和同目录源码；如需复编，可把 paced.rs 定义为同一 Cargo 项目的独立 bin，使用相同的 libc 和 hdrhistogram 依赖。上轮固定的服务与工具来源见[完整工程证据](https://github.com/nazozero/nazo-state/tree/aabd703fa8332d2693b025a7d9ed8d5c4337325b/research/parallel-ack-266)。

复测时每台独立干净目录，只在同一台上串行运行。HOST 为 gb1 或 bfk，控制种子、顺序、部分扩展配置。当前 cgroup 读取及绑核脚本针对本轮 Linux 容器，正式横向比较前先核对实际 CPU/cgroup。脚本对已存在的结果文件拒绝覆盖。

```sh
HOST=gb1
python3 grid.py "$HOST" core
python3 grid.py "$HOST" scale
python3 grid.py "$HOST" durable
python3 hot.py "$HOST"
python3 native.py "$HOST"
python3 open.py "$HOST"
python3 life.py "$HOST"
python3 tail.py "$HOST"
python3 np.py "$HOST"
```

每台 open.py 写 offered.jsonl，归档时加主机前缀。np.jsonl 含两种嵌入式确认合同及对应的重开验证。将所有 JSONL 按仓库 raw 的命名压缩后执行 tables.py。各引擎版本和 CI 回执见 REPORT.md 及 raw 目录。保留主机、轮次、种子、合同和面板才构成配对。
