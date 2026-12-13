"""Layout only, from the same exact J30 slim accounting implementation."""
from pathlib import Path
import sys
arm=sys.argv[1]
assert arm in ('front','back')
d=Path(arm)/'src/byte_memory'
def replace(p,old,new):
    text=p.read_text()
    assert text.count(old)==1,(p,old)
    p.write_text(text.replace(old,new))
replace(d/'table.rs','#[repr(align(64))]\npub(crate) struct Table<','pub(crate) struct Table<')
replace(d/'mod.rs','// The protected table provides cache-line alignment for each shard.\nstruct Shard {','// Align independent owners once, without padding every nested field.\n#[repr(C, align(64))]\nstruct Shard {')
replace(d/'snapshot.rs','#[derive(Default)]\npub struct MemoryShard {','#[derive(Default)]\n#[repr(align(64))]\npub struct MemoryShard {')
old='''pub(crate) struct TableLock {
    inner: RwLock<Table>,
    totals: Account,
}'''
front='''pub(crate) struct TableLock {
    totals: Account,
    inner: RwLock<Table>,
}'''
replace(d/'usage.rs',old,'#[repr(C)]\n'+(front if arm=='front' else old))
# Model the pre-PR representation with its actual alignment even after the
# alignment moved. Preserve both original upper bounds and assert owner alignment.
replace(d/'table/memory_tests.rs','''    struct PreviousTableLock {
        _inner: parking_lot::RwLock<Table>,''','''    #[repr(align(64))]
    struct PreviousTable {
        _table: Table,
    }
    struct PreviousTableLock {
        _inner: parking_lot::RwLock<PreviousTable>,''')
replace(d/'table/memory_tests.rs','    assert!(size_of::<TableLock>() <= size_of::<PreviousTableLock>());','''    assert_eq!(align_of::<Shard>(), align_of::<PreviousShard>());
    assert!(size_of::<TableLock>() <= size_of::<PreviousTableLock>());''')
