"""Reuse H loop and identical inputs. Route only the overwrite; observe via public APIs."""
import random
import json
import sys
from pathlib import Path
from run import run
def make():
    t = Path('driver.rs').read_text()
    t = t.replace(
        '    let sync = Barrier::new(n + 1);',
        '''    use nazo_state::{Change, AccessConfig, AccessMode,
        native::{NativeBackend, search::order, has_subexpiry}};
    let mode = match op.split('_').next().unwrap() {
        "off" => AccessMode::Disabled,
        "lru" => AccessMode::Lru,
        "lrm" => AccessMode::Lrm,
        "lfu" => AccessMode::Lfu,
        _ => panic!(),
    };
    db.configure_access(AccessConfig { mode, lfu_log_factor:0, lfu_decay_minutes:0 }).unwrap();
    let sync = Barrier::new(n + 1);''')
    t=t.replace('"set" | "resize" => put(k, v),','''"off_order" | "lru_order" | "lfu_order" | "lrm_order" => {
                            order::borrowed_update(db,k, |_| (Change::set(v.as_slice()), ())).unwrap();
                            if has_subexpiry(v) { db.native_note_subexpiry(k); }
                        }
                        "lru_update" | "off_update" => db.update_borrowed(k, |_| (Change::set(v.as_slice()),())).unwrap(),
                        "lru_native" | "off_native" => nat.set(k,v).unwrap(),
                        "lru_raw" | "off_raw" => db.set(k,v),''')
    t = t.replace('"set" | "ttl" | "resize" => count % 2,',"_ if op.contains('_') => count % 2,")
    assert 'order::borrowed_update(db' in t and 'db.configure_access' in t
    Path('path.rs').write_text(t)
if __name__=='__main__':
    if sys.argv[1]=='make':
        make()
    else:
        arms=sys.argv[1].split(',')
        routes='off_raw off_update off_order off_native lru_raw lru_update lru_order lru_native lrm_order lfu_order'.split()
        if len(sys.argv)>3: routes=sys.argv[3].split(',')
        rng=random.Random(655158)
        for r in range(int(sys.argv[2])):
            if r%2==0: orders={op:rng.sample(arms,len(arms)) for op in routes}
            for op in rng.sample(routes,len(routes)):
                for arm in (orders[op][::-1] if r%2 else orders[op]):
                    print(json.dumps(run(arm,'path',('byte',op,1,64,256,8192),r,1)),flush=True)
