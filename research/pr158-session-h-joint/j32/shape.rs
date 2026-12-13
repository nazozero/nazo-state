#[test]
fn probe_bank_shape() {
    use std::mem::{size_of,align_of};
    use crate::byte_memory::Shard;
    let db=crate::ByteStore::new(256);
    let k=b"sixteen-byte-key";
    for bytes in [16,64,80] {
        db.set(k,&vec![7_u8;bytes]);
        let s=&db.shards[db.write_route(k).1];
        let base=std::ptr::from_ref(s).addr();
        let g=s.table.read();
        let bank=&g.short;
        visit!(&bank.width, b => {
            eprintln!("bank value={bytes} shard={} align={} data={} width={} signals={} payload={} rows={}",
                size_of::<Shard>(),align_of::<Shard>(),std::ptr::from_ref(&*g).addr()-base,
                std::ptr::from_ref(&bank.width).addr()-base,std::ptr::from_ref(&g.signals).addr()-base,
                std::ptr::from_ref(&b.allocated.payload).addr()-base,std::ptr::from_ref(&b.rows).addr()-base);
        });
    }
}
