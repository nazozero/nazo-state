# 布局及期限消融复现

Rust 1.100.0、Edition 2024，原 WSL2 Docker 镜像 `sha256:6f14b2b4b278ec0d50aa1d69541c304ce0f95e0f6268487aa9924af1c2e9aebe`。使用 guest CPU 4–8，控制器 CPU 9。基线 726dd6b3 的完整 Git archive 放在 `/work/atomic82/candidate.tar`，实际 SHA-256 `dbbb13de919b7115469c511c0234baf7f37e02255eda216980b2d9c4daf64abb`。从 [#82 的固定工具](https://github.com/nazozero/nazo-state/tree/8529bbace6ad1b7e3a16c861f1477c2ae316d866/research/atomic-wire/performance) 复用原已打补丁 `/work/atomic82/harness/acceptance/closed` 源码。把本目录脚本和 Rust 研究驱动复制至 `/work/layout84`。所有命令均在容器执行。

~~~sh
cd /work/layout84
for arm in baseline boxed; do
  mkdir -p "$arm"
  tar -xf /work/atomic82/candidate.tar -C "$arm"
  cp -a /work/atomic82/harness/acceptance/closed/. "$arm/acceptance/closed/"
  (
    cd "$arm"
    cp ../typed_bytes.rs acceptance/closed/
    python3 ../patch_type_driver.py
    target=/work/layout84/base-target
    if test "$arm" = boxed; then
      python3 ../patch_boxed_deadline.py
      target=/work/layout84/boxed-target
    fi
    CARGO_TARGET_DIR="$target" taskset -c 4-8 cargo +1.100.0 build --offline --locked --release -j4 \
      --bin acceptance-closed --manifest-path acceptance/Cargo.toml
  )
done
taskset -c 9 python3 run_panel.py collect
taskset -c 9 python3 run_panel.py summarize --complete

mkdir -p diagnostic
tar -xf /work/atomic82/candidate.tar -C diagnostic
(
  cd diagnostic
  cp ../layout_probe.rs src/store/
  printf '\n#[cfg(test)]\nmod layout_probe;\n' >> src/store.rs
  CARGO_TARGET_DIR=/work/layout84/diag-target taskset -c 4-8 cargo +1.100.0 test --offline --locked --release -j3 --lib --no-run
)
b=$(find diag-target/release -type f -name 'nazo_state-*' -executable)
taskset -c 9 python3 run_layout.py "$b" > layout-rounds.jsonl

for arm in baseline boxed; do
  cp deadline_contract.rs "$arm/examples/layout_deadline_contract.rs"
  target="/work/layout84/contract-$arm-target"
  (
    cd "$arm"
    CARGO_TARGET_DIR="$target" taskset -c 4-8 cargo +1.100.0 build --offline --locked --release -j3 \
      --example layout_deadline_contract
  )
  sha256sum "$target/release/examples/layout_deadline_contract"
  taskset -c 4-8 "$target/release/examples/layout_deadline_contract"
done
(
  cd boxed
  CARGO_TARGET_DIR=/work/layout84/boxed-tests taskset -c 4-8 cargo +1.100.0 test --offline --locked --release -j4 --workspace --all-features
)
~~~

目录与编译目标必须分离。计数验证最初共用目标目录，得到错误的零分配读数。解汇编显示该候选诊断链接了旧泛型体。这些无效收据单列。正式 230 个公开 API 进程从头使用隔离目标和两个实际 ELF。原始 JSON 留在容器，逐轮表保留实际命令以及 stdout/stderr 指纹。归并器验证直方图、操作数和全键 oracle。无 PMU 归因。

[审计](audit.json) · [执行计划](plan.json.gz) · [基线分配验证](contract-baseline.txt) · [消融分配验证](contract-boxed.txt) · [无效诊断](contract-invalid-shared-target.txt)
