# 独立生成的访问历史

主测和留出对照中的四个工作线程会精确重放后续短请求的键。这里保留那个阳性对照，另将每线程暖机 PRNG 的初态异或固定非零常数，生成独立的均匀读流。目标表和对照表使用同样的历史流。测量 RNG、键生成、混合写入和终态保持原样。所有条件在此诊断 ELF 内互比。

每个条件重新建两张等大的表，每张都装入 65,536 个相同键值。每个线程先在指定表进行 32,768 笔真实校验读取，再在目标表完成短程。无预读臂也建两张表。各条件交替调整表的创建/预载先后。10 个新种子，五条件的十种 Williams 顺序使各条件的位置和有向相邻次序平衡。这里“独立”指不用测量流的下一个键来决定预读地址，两个确定性 PRNG 流仍由公开实验种子生成。双表的驻留开销、填充和校验不可当作真实单表业务成本。

在已由 ../build.sh 创建的全新构建目录中运行以下命令。将 $study 设为研究目录绝对路径，将 $build 设为该构建目录。应用补丁后的 ELF 应另行保存，避免与主面板二进制混淆。

```sh
patch -d "$build" -p1 < "$study/previous/previous.patch"
cargo +1.100.0 build --locked --release --manifest-path "$build/acceptance/Cargo.toml" --bin app42 --target-dir "$build/target"
python3 "$study/run.py" "$build/target/release/app42" /tmp/app42-previous.csv --families previous --rounds 10 --seed-base 0xac420200
```

实测 ELF SHA-256 为 80d97fdf082f8239bb627b0a87952492950e750dfa88a751a7e869d8af091ee4。正式结果保留五个条件的逐轮计数，并将请求窗口与含建表、校验、析构的整段 CPU 分列。[逐轮结果](../results/previous.csv)
