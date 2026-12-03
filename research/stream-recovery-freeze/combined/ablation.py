"""Build a diagnostic copy with one window per frame. Seed can also leave WAL uncheckpointed."""
from pathlib import Path
p=Path('src/durable/byte_recovery.rs');s=p.read_text().replace('const WINDOW: usize = 64 * 1024;','const WINDOW: usize = usize::MAX;');p.write_text(s)
p=Path('tools/string-migrate/examples/visit_bench.rs');s=p.read_text().replace('        db.checkpoint()?;', '        if std::env::var_os("NZ_TEST_NO_CHECKPOINT").is_none() { db.checkpoint()?; }');p.write_text(s)

