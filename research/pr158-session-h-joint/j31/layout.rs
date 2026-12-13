#[test]
fn probe_owner_shape() {
    use std::mem::{size_of,align_of};
    use super::Shard;
    let db=crate::ByteStore::new(256);
    let s=&db.shards[0];
    let t=&s.table;
    let base=std::ptr::from_ref(s).addr();
    assert!(base.is_multiple_of(64));
    let totals=&t.totals;
    eprintln!("owner shard={} align={} lock={} table={} rwbase={} data={} plus={} minus={} deadline={} allocated={}",
        size_of::<Shard>(),align_of::<Shard>(),size_of::<TableLock>(),size_of::<Table>(),
        std::ptr::from_ref(&t.inner).addr()-base,t.inner.data_ptr().addr()-base,
        std::ptr::from_ref(&totals.plus).addr()-base,std::ptr::from_ref(&totals.minus).addr()-base,
        std::ptr::from_ref(&s.short_deadline).addr()-base,db.memory_usage().allocated_bytes);
}
