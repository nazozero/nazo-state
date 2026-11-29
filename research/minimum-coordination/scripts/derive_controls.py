#!/usr/bin/env python3
"""Derive separately compiled controls from immutable round-six inputs."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
BASE = '306d40af3cbf2fa591ddc7735064078ce2000903'
PARENT = '2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9'

def blob(sha, path):
    return subprocess.check_output(['git', 'show', f'{sha}:{path}'], cwd=REPO, text=True)

def replace_once(source, before, after):
    assert source.count(before) == 1, before[:100]
    return source.replace(before, after)

baseline = blob(BASE, 'src/store.rs')
common = baseline[:baseline.index('/// An immutable entry')]
common += 'pub use nazo_state::{Change, DuplicateKey, EntryRef, SweepStats};\n\n'
common += baseline[baseline.index('pub(crate) struct Record'):]
common = common.replace('use std::fmt;\n', '')

old_guards = '''        let mut locked: Vec<(usize, RwLockWriteGuard<'_, Table<K, V>>)> = Vec::with_capacity(N);
        for id in order {
            if locked.last().is_none_or(|(last, _)| *last != id) {
                locked.push((id, self.shards[id].0.write()));
            }
        }
        let positions =
            shard_ids.map(|id| locked.binary_search_by_key(&id, |(id, _)| *id).unwrap());'''
new_guards = '''        // The declared footprint already has a const bound. Only guard handles
        // live on the stack; native V and retired records do not.
        let mut distinct = 0;
        for index in 0..N {
            if distinct == 0 || order[index] != order[distinct - 1] {
                order[distinct] = order[index];
                distinct += 1;
            }
        }
        let mut locked: [Option<RwLockWriteGuard<'_, Table<K, V>>>; N] =
            std::array::from_fn(|_| None);
        for (slot, &id) in locked.iter_mut().zip(&order[..distinct]) {
            *slot = Some(self.shards[id].0.write());
        }
        let positions = shard_ids.map(|id| order[..distinct].binary_search(&id).unwrap());'''

old_absent = '''        self.update(key, |entry| {
            if entry.is_some() {
                (Change::Keep, false)
            } else {
                (Change::Put { value, expires_at }, true)
            }
        })'''
new_absent = '''        // Keep an unaccepted candidate outside the protected callback, so its
        // destructor cannot extend the shard critical section.
        let mut unused = Some(value);
        let inserted = self.update(key, |entry| {
            if entry.is_some() {
                (Change::Keep, false)
            } else {
                (
                    Change::Put {
                        value: unused.take().unwrap(),
                        expires_at,
                    },
                    true,
                )
            }
        });
        drop(unused);
        inserted'''

def candidate(source):
    source = replace_once(source, old_guards, new_guards)
    source = replace_once(source, 'locked[positions[i]]\n                .1\n',
                          'locked[positions[i]]\n                .as_ref().unwrap()\n')
    source = replace_once(source, '&mut locked[positions[i]].1;',
                          'locked[positions[i]].as_mut().unwrap();')
    return replace_once(source, old_absent, new_absent)

stack = candidate(common)
fair_wrapper = '''
// Independent diagnostic: fair release for transaction guards only. Point
// operations keep exactly the original parking_lot admission/release policy.
struct TransactionGuard<'a, T>(Option<RwLockWriteGuard<'a, T>>);
impl<T> std::ops::Deref for TransactionGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T { self.0.as_ref().unwrap() }
}
impl<T> std::ops::DerefMut for TransactionGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T { self.0.as_mut().unwrap() }
}
impl<T> Drop for TransactionGuard<'_, T> {
    fn drop(&mut self) {
        RwLockWriteGuard::unlock_fair(self.0.take().unwrap());
    }
}
'''
fair = stack + fair_wrapper
fair = fair.replace('[Option<RwLockWriteGuard<\'_, Table<K, V>>>; N]',
                    '[Option<TransactionGuard<\'_, Table<K, V>>>; N]')
fair = fair.replace('*slot = Some(self.shards[id].0.write());',
                    '*slot = Some(TransactionGuard(Some(self.shards[id].0.write())));')

# Strong mature control: same original table/transaction work, exclusive reads.
mutex = common.replace('RwLockWriteGuard', 'MutexGuard').replace('RwLock', 'Mutex')
mutex = mutex.replace('.read()', '.lock()').replace('.write()', '.lock()')

parked = blob(PARENT, 'research/local-frontier/inline-prototype/src/lib.rs')
parked = parked.replace('use hashbrown::HashTable;',
                        'use hashbrown::HashTable;\nuse parking_lot::{Mutex, MutexGuard};')
parked = replace_once(parked, '    gate: AtomicBool,\n',
                      '    gate: AtomicBool,\n    writers: Mutex<()>,\n')
parked = replace_once(parked, "struct WritePermit<'a, K, V> {\n    shard: &'a Shard<K, V>,\n}",
                      "struct WritePermit<'a, K, V> {\n    shard: &'a Shard<K, V>,\n    _writer: MutexGuard<'a, ()>,\n}")
old_write = parked[parked.index('        let mut spin = Spin(0);', parked.index('    fn write(&self)')):
                   parked.index('        for slot in &self.slots', parked.index('    fn write(&self)'))]
new_write = '''        // Sleeping writer admission is a diagnostic control, not a free
        // replacement: it adds a writer mutex while preserving reader code.
        let writer = self.writers.lock();
        self.gate.store(true, Ordering::SeqCst);
        let permit = WritePermit { shard: self, _writer: writer };
        let mut spin = Spin(0);
'''
parked = replace_once(parked, old_write, new_write)
parked = replace_once(parked, '                    gate: AtomicBool::new(false),',
                      '                    gate: AtomicBool::new(false),\n                    writers: Mutex::new(()),')
parked = parked.replace('use local_frontier_inline::Store;',
                        'use minimum_coordination_controls::parked::Store;')
parked = parked.replace("A writer's SC gate CAS and", "A writer's SC gate store and")
parked = parked.replace('local TTAS', 'local parked')
parked = parked.replace('The closed gate excludes writers; its completed SC reader',
                        'The held writer mutex excludes writers; the closed gate and SC reader')

for name, source in [('stack', stack), ('fair', fair), ('mutex', mutex), ('parked', parked)]:
    header = f'// Derived by scripts/derive_controls.py; source and changes are independently audited.\n'
    source = source.replace('use nazo_state::Store;',
                            f'use minimum_coordination_controls::{name}::Store;')
    (ROOT / 'controls/src' / f'{name}.rs').write_text(header + source)

# This exact candidate is used to generate the small production-source patch.
# It is a deliverable for F, not applied to the root store in this branch.
(ROOT / 'candidate-store.rs').write_text(candidate(baseline))
durable = blob(BASE, 'src/durable.rs')
(ROOT / 'candidate-durable.rs').write_text(replace_once(durable, old_absent, new_absent))
