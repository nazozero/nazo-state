"""One controlled change after e139d8c6. No test hooks in a timed binary."""
from pathlib import Path
import subprocess as sp,sys
def change(root):
    source=root/'src/byte_memory/access.rs'
    assert sp.check_output(['git','hash-object','--no-filters',str(source)],text=True).strip()=='5371284be68f0c96de430ce7c4c087b4638ba565'
    old='''            let previous = slot.load(Ordering::Relaxed);
            let now = seconds();
            if previous >> 8 != now {
                slot.store((now << 8) | (previous & 255), Ordering::Relaxed);
            }'''
    new='''            // Multiple live readers can touch the same record. A delayed
            // reader must not overwrite a newer second, including at wrap.
            let _ = slot.try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
                let now = seconds();
                (old >> 8 != now).then_some((now << 8) | (old & 255))
            });'''
    s=source.read_text()
    assert s.count(old)==1
    source.write_bytes(s.replace(old,new).encode())
if __name__=='__main__':change(Path(sys.argv[1]))
