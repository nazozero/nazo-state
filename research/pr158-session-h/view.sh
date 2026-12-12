set -eu
date
git clone -q --local raw view
python3 - <<'PY'
from pathlib import Path
for name,time in [('table.rs',''),('table/compact.rs','time, ')]:
 p=Path('view/src/byte_memory')/name
 s=p.read_text()
 o=f"""        if self.access.is_some() {{
            return self
                .find(h, k)
                .and_then(|i| self.entry(i, {time}now))
                .map(|row| row.value);
        }}"""
 n=f"""        if let Some(access) = &self.access {{
            let i = self.find(h, k)?;
            let row = self.rows.get_bucket(i).unwrap().entry({time}now)?;
            access.observe(i);
            return Some(row.value);
        }}"""
 assert s.count(o)==1
 p.write_text(s.replace(o,n))
s=Path('native.rs').read_text().replace('    let sync = Barrier::new','''    if std::env::var_os("LRU").is_some() {
        db.configure_access(nazo_state::AccessConfig { mode: nazo_state::AccessMode::Lru, lfu_log_factor:10, lfu_decay_minutes:1 }).unwrap();
    }
    let sync = Barrier::new''')
Path('view.rs').write_text(s)
PY
git -C view diff >view.diff
(cd view; git add src;git write-tree;cargo build -j12 --locked --offline --release -p nazo-state --no-default-features --features fixed-clock,json,key-watch,probabilistic,replication,search,timeseries,vector)
sed 's/native.rs/view.rs/g;s|bin/native-|bin/view-|g' native.sh >link-view.sh
bash link-view.sh raw view
sed 's|bin/native-|bin/view-|g' native.py >read-view.py
sha256sum bin/view-* view.rs view.diff
date
LRU=1 PIN=1 python3 read-view.py raw,view 6 >view-lru.jsonl
PIN=1 python3 read-view.py raw,view 6 >view-disabled.jsonl
date
