"""Apply to an isolated test checkout only. Original four tests run separately."""
from pathlib import Path
import re

p = Path("crates/nazo-state-server/src/replication/effects_tests.rs")
s = p.read_text()
s, n = re.subn(r"Command::begin_enabled\(&db, 0, (inner_args\(\)|outer_args\(\)|args), true\)", r"Command::capture(&db, 0, \1).unwrap()", s)
assert n == 6, n
assert s.count("struct Probe {") == 1
s = s.replace("struct Probe {", """struct Probe {
    disabled: Cell<bool>,
    samples: Cell<usize>,""")
s = s.replace("fn replication_active(&self) -> bool {", """fn replication_active(&self) -> bool {
        self.samples.set(self.samples.get()+1);
        if self.disabled.get() { return false; }""")
s += r'''
#[test]
fn h_inactive_between_active_calls() {
    let _context = IsolatedContext::new();
    let baseline = snapshot();
    let db = Probe::default();
    let parent = Command::capture(&db, 0, outer_args()).unwrap();
    let saved = snapshot();
    assert_ne!(saved.owner, 0);
    let entries = db.entries.borrow().len();
    db.disabled.set(true);
    db.forbidden.set(true);
    CURRENT.with_borrow_mut(|_| {
        assert!(Command::capture(&db, 0, inner_args()).is_none());
    });
    assert_eq!(db.entries.borrow().len(), entries);
    assert_eq!(snapshot(), saved);
    db.disabled.set(false);
    db.forbidden.set(false);
    drop(Command::capture(&db, 0, inner_args()).unwrap());
    assert_eq!(snapshot(), saved);
    drop(parent);
    assert_eq!(snapshot(), baseline);
    assert_eq!(db.samples.get(), 3);
}
'''
p.write_text(s)
