# 固定身份与复现

| 角色 | 固定身份 |
|---|---|
| 生产基线 | [1be418ac](https://github.com/nazozero/nazo-state/commit/1be418ac11b1df90e8291968b74f0a56ea16e70f) |
| 24008 实测源码与作者证据 | [e9531b91](https://github.com/nazozero/nazo-state/commit/e9531b91e65721b6353566b24a35a5e1d716a84c) · [db730299](https://github.com/nazozero/nazo-state/tree/db7302996670c8537c43ecd1a79d849cbf2383b3/research/stream-recovery-freeze) |
| V 24009 | [原签署、i686 反例与实际输入](https://github.com/nazozero/nazo-state/tree/0f8f3e1d25ae16a3134e957ab052d875e22be417/research/v-24009) |
| U 24010 | [正式裁决与原始 Write 数据](https://github.com/nazozero/nazo-state/tree/fead0e499d6968726c4178a46211d2a79c9187be/research/24011/original)。本目录补存 U 原包 local-recovery.csv 及 local-env.json，分别按原包清单核验。 |
| 24011 平台合同 | [8b23d5f6](https://github.com/nazozero/nazo-state/commit/8b23d5f6b51eca61a64819d047c0de6fc8e55fd8) · [fead0e49](https://github.com/nazozero/nazo-state/tree/fead0e499d6968726c4178a46211d2a79c9187be/research/24011) |
| 24012 最终对象、实际 ELF 和 CI | [01927d9f](https://github.com/nazozero/nazo-state/commit/01927d9fb8b19c7429d279bd29315111f87b5611) · [3a7e40ef](https://github.com/nazozero/nazo-state/tree/3a7e40ef26e96920383d1b1962acb2bd05c25572/research/explicit-stream-integration) · [Push CI](https://github.com/nazozero/nazo-state/actions/runs/47026435202) · [PR CI](https://github.com/nazozero/nazo-state/actions/runs/47026442108) |
| 本次审查 | 最终树 4184be87c207e0bc1b85041a0f8a239d72a22a7a，185 个清单输入通过。Cargo.lock SHA-256 为 9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02。Rust 1.100.0、LLVM 23.1.5、x86_64 Linux。 |

独立 Git 检出、专属源码导出与构建目录。此次读取了原始证据，不重跑 24008–24012 测量和故障矩阵。verify.py 复核 Git 差异、24012 全部 18 个收据哈希、两份 ELF 和 fixture、每条路径的真实 syscall 序列、16 个编译诊断、跨版本时钟区间、CI 与故障注入结果、U 的原始行与配对统计。elf_sections.py 单独读取真实 ELF 的 .text。复核自带文件使用 SHA256SUMS。

### 复现

在已检出本审计分支的仓库根目录，用标准 Python 3.11+ 和 Git 执行下列命令。独立构建需要 x86_64 Linux、GNU binutils、仓库指定的 Rust/Cargo 及锁定依赖。

```sh
set -eu
A=$(pwd)/docs/audits/100-final-adoption
git fetch origin main candidate/streaming-byte-recovery evidence/streaming-byte-recovery evidence/explicit-stream-integration evidence/24011-platform audit/v-24009
(cd "$A" && sha256sum -c SHA256SUMS)
python3 "$A/verify.py"
S=01927d9fb8b19c7429d279bd29315111f87b5611
E=3a7e40ef26e96920383d1b1962acb2bd05c25572
C=db7302996670c8537c43ecd1a79d849cbf2383b3
T=$(mktemp -d)
git worktree add --detach "$T/src" "$S"
(cd "$T/src" && python3 tools/source_manifest.py check)
git show "$E:research/explicit-stream-integration/measured.tar.xz" > "$T/final.xz"
git show "$C:research/stream-recovery-freeze/measured-elf.tar.xz" > "$T/old.xz"
python3 -m tarfile -e "$T/final.xz" "$T/final"
python3 -m tarfile -e "$T/old.xz" "$T/old"
git show "$C:research/stream-recovery-freeze/probe.rs" > "$T/src/examples/freeze_probe.rs"
export CARGO_TARGET_DIR="$T/target"
(cd "$T/src" && cargo build --release --locked -p nazo-state-server && cargo rustc --release --locked --features fixed-clock --example freeze_probe -- --cfg split_candidate)
python3 "$A/elf_sections.py" u-original="$T/old/split/probe" measured-probe="$T/final/freeze_probe" rebuilt-probe="$T/target/release/examples/freeze_probe" measured-service="$T/final/nazo-state-server" rebuilt-service="$T/target/release/nazo-state-server"
```

同一源码重建会受源码路径、链接器等影响。每次重建保留自己的 ELF 哈希；可按段核查同异，不将新 ELF 冒充已计时对象。原始配对结果与本轮复算见 [verified.json](verified.json)。下一会话从仓库的[交接文件](../../convergence/HANDOFF.md)恢复。
