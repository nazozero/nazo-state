from pathlib import Path
import sys
p=Path('source/src/byte_memory/table/compact.rs')
old=sys.argv[1]=='old'
p.write_text(p.read_text()+'''
#[cfg(test)]
#[test]
fn measure_geometry_269(){
 let w=std::env::var("WIDTH").unwrap().parse::<usize>().unwrap();
 let store=crate::ByteStore::new(256);
 let val=vec![5u8;w];
 for i in 0..1048576u64 {let mut k=[0x5b;16];k[..8].copy_from_slice(&i.to_le_bytes());store.put(&k,&val,None).unwrap();}
 let mut owned=0usize;let mut inline=(0,0,0);let mut heap=(0,0,0,0);
 for shard in &store.shards {let t=shard.table.read();
 visit!(&t.short.width,b=>{if let Some(r)=b.rows.iter().next(){if size_of_val(r)==8 {owned+=b.rows.len()*(size_of_val(&r.body)+size_of_val(&r.deadline)).next_multiple_of(std::mem::align_of_val(&r.deadline));}}inline.0+=b.rows.len();inline.1+=b.rows.capacity();inline.2+=b.rows.iter().next().map_or(0,|r|((b.rows.capacity()*8/7).next_power_of_two())*size_of_val(r));});
 let rows=&t.heap.rows;heap.0+=rows.len();heap.1+=rows.capacity();heap.2+=rows.iter().next().map_or(0,|r|(rows.capacity()*8/7).next_power_of_two()*size_of_val(r));
 heap.3+=rows.iter().map(|r|'''+('r.body.data.len()' if old else 'r.body.data.len()')+''').sum::<usize>();
 }
 println!("GEOMETRY width={w} inline_live={} inline_capacity={} inline_bucket_bytes={} heap_live={} heap_capacity={} heap_bucket_bytes={} heap_payload_bytes={} boxed_requested={owned}",inline.0,inline.1,inline.2,heap.0,heap.1,heap.2,heap.3);
}''')
