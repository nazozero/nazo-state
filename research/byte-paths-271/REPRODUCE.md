# Reproduce #120 follow-up

All timing inputs run only Nazo-State. The comparison uses the prior frozen panel and adapter at [6e6a9a76](https://github.com/nazozero/nazo-state/tree/6e6a9a76ce88e4f497f742239d7e2564945f22cf/research/byte-collections-270). Production reference `8c3179143f9427d931bff7b1e2d4f64a2d283e23`; prior candidate `bddfb7b424e518f522e7e835e9aa3eb632f96068`; experimental code `b87c9a96d7217786982df74ac4a5a8fb85f7736d`. Results are Codex engineering measurements on shared machines. There is no independent personnel signoff.

Use Rust 1.100.0 x86_64 Linux, the existing driver/test/driver/Cargo.toml (ThinLTO, one codegen unit) and its lock, and the corresponding source checkout with its Cargo.lock. Use the actual core/driver release profiles. Native base is the unchanged generic store within the same ABI executable as candidate in each full panel; in the three-arm focused gate, native base uses the prior ABI. TCP base and prior are the original two server ELF files. The server and load generator have disjoint CPU masks from common261.py; native callers are individually pinned. Check gb1-elf.txt, bfk-elf.txt and each stage/raw/*-elf.sha before interpreting measurements. The 6e6a9a76 build and source instructions also identify meter, hot and paced. Never substitute a regenerated ELF for the historic measured identity.

Use a private Linux directory. Place the candidate in source/ and driver/test/ from the pinned earlier evidence in test/. Execute builds from the same location and deploy identical measured artifacts to the two hosts:

```sh
cargo build --release --locked --manifest-path source/Cargo.toml -p nazo-state-server
cargo build --release --locked --manifest-path test/driver/Cargo.toml --bin iface
cargo test --release --locked --all-features --workspace --manifest-path source/Cargo.toml
```

Native and TCP have separate contracts; all paired observations use identical seeds, workload, routing policy, affinity and result checks. Preexisting explicit byte-store API and service semantics are used unchanged in the driver. The native SET GET loop supplies reusable borrowed bytes to the byte API and constructs the owned Vec for the generic API inside the timing window. Both must return the complete old bytes. Small and large TCP use the same client. Do not compare 65,536-command controls to the 4,096-key panel: “get-long” still uses 4 KiB values but 65,536 commands and 65,536 keys. P99 is eligible only where the inherited sample-count gate passes.

Copy driver/second/*.py at 6e6a9a76 into each fresh host output directory. Also place the ELF files named in panel-run.sh, and our focus.py, position.py, lock-run.py and trace.py. Full pre/post two-arm panels use three rounds per host for common cells. Run panel-run.sh once for each build in separate directories. Prior and experimental full panels both have 2,102 pairs. In focus.py and position.py the rotated arm order is reversed between machines. The main pre and post performance panels run separately from the engine and client builds.

```sh
sh panel-run.sh gb1                 # second host uses bfk
python3 focus.py gb1 baseline base prior
python3 focus.py gb1 gate base prior new
python3 position.py gb1
python3 lock-run.py gb1
python3 trace.py gb1               # small standalone syscall trace
```

position.py uses inside-abi, the exact experimental algorithm with the allocation/copy and lock acquisition lines swapped; build.sh records the edit. The same-ELF diagnostic (SHA-256 c94e5bda87ba7df85b1c8ac3e58faad294aabdf58de4d67550555f4b7cc16fe1) starts from b87c9a9, applies probe-lock.py and rebuilds. One process selects one order. Timestamps sample every 32nd operation; reported hold time covers acquisition through exchange, before release bookkeeping. Represented CPU and timestamp perturbation exclude diagnostic throughput from the acceptance table. This diagnostic is absent in source b87c9a9.

Compile the syscall observer with `cc -shared -fPIC -O2 send_count.c -o count.so -ldl`. trace.py issues one validated request sequence (64 batches × 16 GET) per arm without concurrent writers. It records send/sendmsg/writev lengths and accepted bytes on sends of at least 4 KiB; no payload capture. The first observer version missed libc writev; its incomplete zero count was discarded and the missing event was included before drawing conclusions. The first longer focus pilot mistakenly used more commands than keys, which the inherited meter rejects up front; corrected to 65,536 keys and kept each pilot separate from the complete balanced repetitions.

Replay statistics on the archived JSON lines:
```sh
python3 stats.py pre
python3 stats.py post
python3 evidence.py
```
pre and post raw files include all underlying timing rows and the separate 12/12 Write/Sync restart controls per stage. focus-pairs.csv contains all per-host rounds of the targeted studies; post/pairs.csv keeps complete absolute values, paired ratios, CPU, eligible tails and PSS with denominator identity. No allocator replacement, production release or merge is part of this work.

gb1 的三臂 gate 专项 15:54:31.453–15:54:39.965；另行运行的发送跟踪 15:54:37.712–37.820 在其中重叠了 108 ms，编译该跟踪库也与此短窗邻近。保留全部轮次，不用专项单独签署吞吐。两次完整面板均未运行该探针。
