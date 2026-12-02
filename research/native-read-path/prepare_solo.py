#!/usr/bin/env python3
"""Use the public API arms independently so resident memory can be attributed."""
from pathlib import Path
import sys
bench = Path(sys.argv[1]) / "acceptance/observer/native_read.rs"
s = bench.read_text()
a = s.index("    let nazo = Store::with_shards")
b = s.index("    let domain:", a)
s = s[:a] + """    let engine = match c.engine.as_str() {
        "nazo" => 0,
        "kevy" => 2,
        other => panic!("unexpected engine {other:?}"),
    };
    let nazo = (engine == 0).then(|| Store::with_shards(c.keys, c.shards));
    let kevy = (engine == 2).then(|| Kevy::open(
        KevyConfig::default().with_shards(c.shards).with_ttl_reaper_manual()
    ).unwrap());
    for (i, k) in d.keys.iter().enumerate() {
        if let Some(nazo) = &nazo {
            nazo.insert(*k, d.value(i, 0).to_vec());
            nazo.read(k, |v| assert_eq!(v.unwrap(), d.value(i, 0)));
        }
        if let Some(kevy) = &kevy {
            kevy.set(k, d.value(i, 0)).unwrap();
            kevy.get_with(k, |v| assert_eq!(v.unwrap(), d.value(i, 0))).unwrap();
        }
    }
""" + s[b:]
a = s.index('    let watch =')
b = s.index('    let barrier =', a)
s = s[:a] + """    let phases = (if rep % 2 == 0 { [0, 2] } else { [2, 0] }).map(|mode| (engine, mode));
""" + s[b:]
s = s.replace('nazo.read(&keys[i],', 'nazo.as_ref().unwrap().read(&keys[i],')
s = s.replace('kevy.get_with(&keys[i],', 'kevy.as_ref().unwrap().get_with(&keys[i],')
a = s.index('                        1 => phase(')
b = s.index('                        2 => phase(', a)
s = s[:a] + s[b:]
s = s.replace('            let before = cpu(libc::CLOCK_PROCESS_CPUTIME_ID);',
"""            let (rss, pss) = memory();
            let before = cpu(libc::CLOCK_PROCESS_CPUTIME_ID);""")
s = s.replace('"block":rep,', '"rss_kib":rss,"pss_kib":pss,"block":rep,')
s = s[:s.index('#[unsafe(no_mangle)]')] + """
fn memory() -> (u64, u64) {
    let summary = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let field = |name| {
        let value = summary.lines().find_map(|line| line.strip_prefix(name)).unwrap();
        value.split_whitespace().next().unwrap().parse().unwrap()
    };
    (field("Rss:"), field("Pss:"))
}
"""
bench.write_text(s)
