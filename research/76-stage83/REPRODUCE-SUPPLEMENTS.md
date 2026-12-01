# 原生动态/静态与计划到达补充复现

两个补充都在其余定向进程之间获取 /tmp/nazo-state-round5-timing.lock，不和同容器的正式进程并行。工作目录与候选 checkout 分离。

## 原生调用对照

从不可变 ce961375 检出根库并执行 python3 tools/source_manifest.py check。启动 Rust 1.100.0 的 cargo 环境。将本目录 dyn 的 original.rs 和 Cargo.toml.in 与 adapt-dyn83.py 放到新目录。原始驱动来自 34b21e22ab81428acd158a8cb513801427c473c4 的 research/42-bounded-atomic-read/native/main.rs。

~~~bash
# ./Cargo.lock 是归档生成的独立驱动锁，不是候选 checkout 的根锁。
export FROZEN83=/absolute/checkout/ce961375
mkdir -p driver/src
python3 adapt-dyn83.py
cp Cargo.lock driver/Cargo.lock
cargo +1.100.0 build --offline --locked --release --manifest-path driver/Cargo.toml
test ! -e dyn83.replay.jsonl
flock /tmp/nazo-state-round5-timing.lock sh -eu -c '
  for rep in 0 1 2 3 4; do
    taskset -c 260 driver/target/release/f82-native-reads "$rep"
  done
' > dyn83.replay.jsonl
~~~

实跑路径与追加步骤在 build.sh 和 run.sh，具体 ELF、编译器和输入散列见 manifest.sha256。替换 guest CPU 时选择已分配核并记录。每条主表按其独立计时口径，父进程与编译阶段不计入 CPU/op。

## 有界计划到达

准备两个 *实际被测* release。历史服务从 fc14d56a 用 research/75-service/Cargo.toml 的 nazo-service-research，候选从 ce961375 用 cargo +1.100.0 build --release --locked -p nazo-state-server。继承工具从 5eed12dba91802e6edf3b2e85395a4883484f672 取出 research/75-service。脚本在启动子进程前锁定两份实际 ELF SHA、双臂顺序和到达计划。

~~~bash
taskset -c 253,254,256,258,260 python3 offered/offered83.py \
  --inherited /absolute/checkout/5eed12d/research/75-service/round82 \
  --candidate /absolute/checkout/ce961375/target/release/nazo-state-server \
  --baseline /absolute/checkout/fc14d56a/research/75-service/target/release/nazo-service-research \
  --output /absolute/new/stage83-offered
~~~

原始结果由 offered/summarize.py 复核。该阶段没有完整等完成量配对。更高持续负载与 release 结论交 U/V 的独立验收。
