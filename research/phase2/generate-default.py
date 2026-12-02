from pathlib import Path
p=Path('research/phase2/harness/interfaces')
s=(p/'adapter.rs').read_text().replace('Config::default().with_shards(shards).with_ttl_reaper_manual()', 'Config::default()')
(p/'default-adapter.rs').write_text(s)
s=(p/'iface.rs').read_text().replace('mod adapter;','#[path="default-adapter.rs"]\nmod adapter;')
(p/'default.rs').write_text(s)
