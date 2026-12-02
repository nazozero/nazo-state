"""Apply bounded finite/mixed lifetimes to F's native delete driver; work outside its timer."""
from pathlib import Path
import sys
source,dest=map(Path,sys.argv[1:3])
s=source.read_text()
old="    for k in 0..KEYS { db.insert(k, k as u64); }"
assert s.count(old)==1
dest.write_text(s.replace(old,'''    let end = Instant::now() + std::time::Duration::from_secs(1200);
    let density = std::env::var("FINITE_EVERY").map(|s| s.parse::<usize>().unwrap()).unwrap_or(1);
    for k in 0..KEYS {
        if k % density == 0 { db.insert_until(k,k as u64,end); }
        else { db.insert(k,k as u64); }
    }'''))
