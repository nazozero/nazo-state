"""Two changes to X/pulse. Neither touches allocation nor peak nor the observed sum."""
from pathlib import Path
import sys
arm=sys.argv[1]
assert arm in ('gap','hint','both')
p=Path(arm)/'src/byte_memory/usage.rs'
s=p.read_text()
if arm in ('gap','both'):
    a='''#[derive(Default)]
pub(super) struct Totals {
    allocated: AtomicUsize,
    peak: AtomicUsize,
    keys: AtomicUsize,
    payload: AtomicUsize,
    generation: AtomicUsize,
    transition: parking_lot::Mutex<()>,
    lanes: [Lane; LANES],
}'''
    assert s.count(a)==1
    s=s.replace(a,'''#[derive(Default)]
#[repr(C)]
pub(super) struct Totals {
    allocated: AtomicUsize,
    peak: AtomicUsize,
    keys: AtomicUsize,
    payload: AtomicUsize,
    lanes: [Lane; LANES],
    generation: AtomicUsize,
    transition: parking_lot::Mutex<()>,
}''')
if arm in ('hint','both'):
    i=s.index('        let round = self.generation.load(Ordering::Relaxed);',s.index('fn adjust('))
    j=s.index('        let lane = &self.lanes',i)
    s=s[:i]+'''        // The primary is always valid, even in split mode. The hint
        // chooses a destination only. It never carries data or an address.
        thread_local! { static DIRECT: std::cell::Cell<u8> = const {std::cell::Cell::new(0)}; }
        let left = DIRECT.get();
        if left != 0 {
            DIRECT.set(left - 1);
            if bytes != 0 { self.payload.fetch_add(bytes, Ordering::SeqCst); }
            if keys != 0 { self.keys.fetch_add(keys, Ordering::SeqCst); }
            return;
        }
        let round = self.generation.load(Ordering::Relaxed);
        if round & 1 == 0 {
            let conflict = Self::update(&self.payload, bytes) | Self::update(&self.keys, keys);
            if conflict { self.split(round) } else { DIRECT.set(u8::MAX); }
            return;
        }
'''+s[j:]
p.write_text(s)
