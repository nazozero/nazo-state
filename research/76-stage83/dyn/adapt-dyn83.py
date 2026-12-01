from pathlib import Path
import hashlib,json,os,subprocess
root=Path(__file__).resolve().parent
src=root/"driver/src/main.rs"
s=(root/"original.rs").read_text()
def swap(old,new):
 global s
 assert s.count(old)==1,old
 s=s.replace(old,new)
swap(".read_many(black_box(request)",".read_many_dyn(black_box(request)")
swap("if N >= 32 { 20_000 } else { 85_000 }","300_000")
swap("work(2_000);","work(20_000);")
swap("let mut latency = Vec::with_capacity(8192);","let mut latency = Vec::with_capacity(120_000);")
swap("for i in 0..8192 {","for i in 0..120_000 {")
swap('latency_samples\\":8192','latency_samples\\":120000')
swap("        let name = method.name();",'''        let name = method.name();
        let memory = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
        let sample = |key: &str| -> u64 {
            memory.lines().find_map(|l| {
                l.strip_prefix(key).map(|v| v.split_ascii_whitespace().next().unwrap().parse().unwrap())
            }).unwrap()
        };
        let rss = sample("Rss:");
        let pss = sample("Pss:");''')
swap('latency_samples\\":120000,','latency_samples\\":120000,\\"rss_kib\\":{rss},\\"pss_kib\\":{pss},')
swap("for shards in [1, 256] {","for shards in [256] {")
swap("        scenario::<8, 1>(shards, round);\n","")
src.write_text(s)
crate=Path(os.environ["FROZEN83"]).resolve()
manifest=(root/"Cargo.toml.in").read_text().replace("@ROOT@",json.dumps(str(crate))).replace('debug = 1','debug = 1')
(root/"driver/Cargo.toml").write_text(manifest)
(root/"driver/Cargo.lock").write_bytes((crate/"Cargo.lock").read_bytes())
