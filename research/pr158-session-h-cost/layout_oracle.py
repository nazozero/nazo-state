"""Reuse the previous nested observation oracle, including zero and the full u64 domain."""
from pathlib import Path
import sys
check=Path('../nested.rs').read_text()
field='database()' if sys.argv[1]=='alayout' else 'database'
check=check.replace('    Probe::start(parent).location(7, true).cancel();', '''
    assert_eq!(ACTIVE.get().unwrap().DATABASE, None);
    for db in [0, u64::MAX] {
        Probe::start(parent).location(db, false).cancel();
        assert_eq!(ACTIVE.get().unwrap().DATABASE, Some(db));
    }
    Probe::start(parent).location(7, true).cancel();'''.replace('DATABASE',field))
check=check.replace('a.database, Some(7)', 'a.'+field+', Some(7)')
with Path("crates/nazo-state-server/src/diagnostics.rs").open("a") as f:
    f.write(check)
