# 证据索引与复现

生产 `1be418ac11b1df90e8291968b74f0a56ea16e70f`，候选 `e9531b91e65721b6353566b24a35a5e1d716a84c`，作者证据 `db7302996670c8537c43ecd1a79d849cbf2383b3`。所有本轮输入和输出均由 SHA256SUMS 覆盖，清单不包括自身。生产与候选从 GitHub 独立检出，V 的审计分支以候选为父，仅附加此目录。

| 文件 | 内容 |
|---|---|
| raw/count0.wal、raw/count1.wal | 最小 34 字节与 40 字节 WAL，完整长度 / 反码 / CRC。零操作文件 SHA-256 为 032be10265ac707841c25564b74c13e671ee261ae057c3f31b0a7e522db219b2 |
| minimal.py、services.py、raw/minimal.jsonl、raw/{b,c}{32,64}.jsonl | 真服务的最小输入、进程开库结果及实际 GET。b 为生产，c 为候选。先读服务宣布的就绪地址，再发送 RESP |
| raw/v-elf.tar.gz、raw/build.txt | V 实际执行的 4 个 release 服务、2 个原生观察器及 2 个测试时钟 / I/O shim，含摘要与 Build ID |
| raw/identity.txt、raw/author-verify.txt、raw/codec.txt | 逐文件源码清单、锁和不变模块；作者原始 ELF、Build ID、两个归档；实际锁定 Serde/Postcard 源码指纹 |
| raw/checkout-*.txt、raw/ci-*.json | 来自 GitHub 的本次 CI 结果、实际 checkout 及临时合并树。作者 CI 与 V 实验分别归属 |
| raw/frozen-tests.txt、raw/lengths-replayed.jsonl | 从候选独立构建运行原测试，及作者归档 ELF 的十项长度控制重放 |
| native.rs、native.py、staged.rs、staged.py、raw/native.txt、raw/staged.txt | 非 Clone 用户解码、真实外部锁、失败帧不发布、暂存分配释放与文件保留 |
| extra.py、clock_gate.c、equal_clock.py、equal_clock.c、raw/ttl-cross.jsonl、raw/exact-expiry.txt | 两种启动程序跨版本读写、Checkpoint、末尾 Write 屏障；真实时间流逝与合成时钟等值控制 |

## 直接复核阻断项

在支持 i686 用户态的 x86_64 Linux 上执行，需要 32 位动态加载器与运行库。这是两个实际 ELF 架构间的对照，不用模拟整数宽度。为复现所有文件而非覆盖归档，可将以下命令放在空的临时目录中执行。

```sh
EVIDENCE=/absolute/path/to/research/v-24009
(cd "$EVIDENCE" && sha256sum -c SHA256SUMS)
tar xf "$EVIDENCE/raw/v-elf.tar.gz"
python3 "$EVIDENCE/minimal.py" b32="$PWD/elfs/b-32" c32="$PWD/elfs/c-32" b64="$PWD/elfs/b-64" c64="$PWD/elfs/c-64"
cmp count0.wal "$EVIDENCE/raw/count0.wal"
cmp count1.wal "$EVIDENCE/raw/count1.wal"
python3 "$EVIDENCE/native.py" "$PWD/elfs/observer"
python3 "$EVIDENCE/staged.py" "$PWD/elfs/staged"
python3 "$EVIDENCE/extra.py" "$PWD/elfs/b-64" "$PWD/elfs/c-64" "$PWD/elfs/clock_gate.so"
python3 "$EVIDENCE/equal_clock.py" "$PWD/elfs/equal_clock.so" "$PWD/elfs/b-64" "$PWD/elfs/c-64"
```

## 自行重建

使用 Rust 1.100.0、Edition 2024 的 Linux GNU 工具链。V 从干净的 rust:1.100.0-slim-trixie 容器开始。安装 gcc-multilib、libc6-dev-i386、Python 3，并运行 rustup target add i686-unknown-linux-gnu。将基线与候选的 Git archive 分别解包到 /review/base 和 /review/candidate。所有生产二进制以锁定依赖构建，默认 release profile 沿用 Cargo.toml；审计观察器为独立 crate。重建路径、链接器及基础镜像差异可改变 ELF 摘要。实测身份见 raw/build.txt。

```sh
for arm in b c; do
  src=/review/base
  if test "$arm" = c; then src=/review/candidate; fi
  (cd "$src" && CARGO_TARGET_DIR=/review/target-$arm cargo build --release --locked -p nazo-state-server)
  (cd "$src" && CARGO_TARGET_DIR=/review/target-$arm cargo build --release --locked --target i686-unknown-linux-gnu -p nazo-state-server)
done
(cd /review/candidate && CARGO_TARGET_DIR=/review/target-c cargo test --release --locked --features fixed-clock --test byte_reopen)
mkdir -p /review/tests/observer/src/bin
cp "$EVIDENCE/observer.toml" /review/tests/observer/Cargo.toml
cp "$EVIDENCE/observer.lock" /review/tests/observer/Cargo.lock
cp "$EVIDENCE/native.rs" /review/tests/observer/src/main.rs
cp "$EVIDENCE/staged.rs" /review/tests/observer/src/bin/staged.rs
(cd /review/tests/observer && CARGO_TARGET_DIR=/review/target-v cargo build --release --locked)
cc -O2 -shared -fPIC "$EVIDENCE/clock_gate.c" -ldl -o clock_gate.so
cc -O2 -shared -fPIC "$EVIDENCE/equal_clock.c" -ldl -o equal_clock.so
```

services.py 接受标签和服务绝对路径，可重做四份逐例收据。identity.py 接受两个 Git 源码 tar、作者冻结证据目录和十项控制重放文件。作者原始组合结果、失败诊断、逐轮耗时、术语、测量环境均可从[作者不可变交接](https://github.com/nazozero/nazo-state/tree/db7302996670c8537c43ecd1a79d849cbf2383b3/research/stream-recovery-freeze)恢复。
