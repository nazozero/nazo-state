# 复现

main 基线 8c3179143f9427d931bff7b1e2d4f64a2d283e23，候选 84464408005910d3518c603ed60df07e69f3c306。工作目录需要固定 Rust 1.100.0、系统 C 链接器、Python 3、8 个可用逻辑 CPU。每台建立新目录，复制这里的 driver 文件和主线 research/command-panel-267/driver 下的 common261.py、grid.py、hot.py、open.py。raw 下保留每种已测 ELF 的哈希。默认分片基于当前进程可用 CPU，使用 taskset 约束，不硬编码到所有场景。

```sh
git -C /path/to/nazo-state archive --format=tar.gz -o "$PWD/base.tgz" 8c3179143f9427d931bff7b1e2d4f64a2d283e23
git -C /path/to/nazo-state archive --format=tar.gz -o "$PWD/new.tgz" 84464408005910d3518c603ed60df07e69f3c306
# build.sh and build-native.sh use a private ./cc, ./rustup and ./cargo.
# In a standard toolchain adjust those paths to the installed equivalents.
sh build.sh
sh build-native.sh
python3 extra.py
HOST=gb1  # bfk on the second host
python3 panel.py "$HOST" tcp
python3 hot268.py "$HOST"
python3 offer268.py "$HOST"
python3 panel.py "$HOST" embedded
python3 boundary.py "$HOST"
python3 confirm.py
python3 panel_confirm.py "$HOST" tcp
python3 panel_confirm.py "$HOST" embedded
python3 footprint.py "$HOST"
```

meter、hot、paced 均使用 267 验证过的二进制，按该轮 REPRODUCE.md 从 meter.rs、hot.rs、paced.rs 构建时须记录新的 ELF 身份。基线/候选服务在相同路径按次序构建，再分发至另一台；嵌入式只是一个 abi 执行件，包括两条 Nazo 公开 API。原驱动 Cargo.lock 包含历史竞品依赖，但本轮没有执行竞品。

原始 JSONL 按主机名保存（将本机 offered.jsonl 命名为 HOST-offer.jsonl），gzip 归档。以下命令核验已发布的收据并重建汇总表：

```sh
sha256sum -c SHA256SUMS
python3 stats.py
sha256sum -c SHA256SUMS
```
