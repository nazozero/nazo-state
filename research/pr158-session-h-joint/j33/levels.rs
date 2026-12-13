use nazo_state::{ByteStore,MemoryIntrospection};
use std::{hint::black_box,time::Instant};

fn allocated(db:&ByteStore)->usize {
    #[cfg(new_api)]
    {MemoryIntrospection::memory_allocated(db).unwrap()}
    #[cfg(not(new_api))]
    {MemoryIntrospection::memory_usage(db).unwrap().allocated_bytes}
}
fn main(){
    let args: Vec<_>=std::env::args().skip(1).collect();
    let arm=&args[0];
    let r: usize=args[1].parse().unwrap();
    for n in [1usize,64,256,1024,65536] {
        let db=ByteStore::new(n);
        let empty=db.memory_usage();
        assert_eq!(empty.allocated_bytes, allocated(&db));
        for k in 0..100usize {
            db.set(&k.to_le_bytes(),&[7;64]);
            db.set(&k.to_le_bytes(),&[8;65]);
        }
        let expected=db.memory_usage();
        assert_eq!((expected.keys,expected.payload_bytes),(100,7300));
        assert_eq!(expected.allocated_bytes, allocated(&db));
        for full in [r%2==0,r%2!=0] {
            let iters=if full {(8_388_608 /n).min(1_048_576)}else{1_048_576};
            let start=Instant::now();
            for _ in 0..iters {
                if full {assert_eq!(black_box(black_box(&db).memory_usage()),expected);}
                else {assert_eq!(black_box(allocated(black_box(&db))),expected.allocated_bytes);}
            }
            let nanos=start.elapsed().as_nanos();
            println!("{{\"arm\":\"{arm}\",\"r\":{r},\"shards\":{n},\"empty\":{},\"allocated\":{},\"payload\":{},\"full\":{full},\"iters\":{iters},\"ns\":{nanos}}}",empty.allocated_bytes,expected.allocated_bytes,expected.payload_bytes);
        }
    }
}
