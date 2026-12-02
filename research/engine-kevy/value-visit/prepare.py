"""Change only the consumer of each public read, outside the engine."""
from pathlib import Path
import sys

p = Path(sys.argv[1]) / "acceptance/observer/native_read.rs"
s = p.read_text()
a = s.index("    let domain: usize")
s = s[:a] + '''    let visit = std::env::var("VISIT").unwrap();
    let (observe, expected): (fn(Option<&[u8]>) -> u64, Vec<u64>) = match visit.as_str() {
        "presence" => (|v| u64::from(v.is_some()), (0..c.keys).map(|_| 1).collect()),
        "length" => (|v| v.unwrap().len() as u64, (0..c.keys).map(|i| d.value(i, 0).len() as u64).collect()),
        "first" => (|v| u64::from(v.unwrap()[0]), (0..c.keys).map(|i| u64::from(d.value(i, 0)[0])).collect()),
        "ends" => (|v| fingerprint(v.unwrap()), (0..c.keys).map(|i| d.fingerprints[i][0]).collect()),
        _ => unreachable!(),
    };
''' + s[a:]
s = s.replace("    let barrier =", "    let expected = &expected;\n    let barrier =")
s = s.replace("a.wrapping_add(d.fingerprints[rng.next() as usize % domain][0])","a.wrapping_add(expected[rng.next() as usize % domain])")
s = s.replace("verify(v.map(Vec::as_slice), d, i, hit)", "observe(v.map(Vec::as_slice))").replace("verify(v, d, i, hit)", "observe(v)")
s = s.replace('"rss_kib":rss', '"visit":visit,"rss_kib":rss')
s = s.replace("2_097_152", "524_288")
# One measured 4-worker phase yields >=100,000 1:16 samples. Full preload independently checked by prepare_solo.
assert "fn memory()" in s and s.count("observe(v") == 2 and s.count("expected[rng") == 1
p.write_text(s)
