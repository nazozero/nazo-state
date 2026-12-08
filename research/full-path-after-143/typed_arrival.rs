//! Ordinary Sync. One synchronous writer per connection to the embedded API.
//! An overdue operation keeps its planned timestamp even if its writer is busy.
use nazo_state::{PersistentStore,WriteStore};
use std::{env,path::Path,sync::{Arc,Barrier},time::Duration};

fn ns(clock:i32)->u64 {
    unsafe extern "C" {fn clock_gettime(clock:i32,t:*mut[i64;2])->i32;}
    let mut x=[0;2];assert_eq!(unsafe{clock_gettime(clock,&mut x)},0);(x[0]*1_000_000_000+x[1])as u64
}
#[derive(Clone,Copy)]struct Op { due:u64, start:u64, end:u64 }
fn p99(mut x:Vec<u64>)->u64 {x.sort_unstable();x[(x.len()*99).div_ceil(100)-1]}
fn main(){
    let a:Vec<_>=env::args().collect();
    let path=Path::new(&a[1]);let rate:u64=a[2].parse().unwrap();let n:usize=a[3].parse().unwrap();
    let threads=4;
    drop(WriteStore::open_with_shards(path,64).unwrap());
    let db=Arc::new(PersistentStore::<true>::open_with_shards(path,64).unwrap());
    let typed=db.typed::<u64,u64>();let barrier=Barrier::new(threads);
    let epoch=ns(1)+100_000_000;
    let rows=std::thread::scope(|scope|{
        (0..threads).map(|id|{
            let typed=&typed;let barrier=&barrier;
            scope.spawn(move||{
                let mut rows=Vec::with_capacity(n);
                barrier.wait();std::thread::sleep(Duration::from_nanos(epoch.saturating_sub(ns(1))));
                let c=ns(3);
                for i in 0..n {
                    let val=(id*n+i) as u64;
                    let due=if rate==0 {0}else{epoch+((i*threads+id) as u64)*1_000_000_000/rate};
                    if rate>0 {
                        let delay=due.saturating_sub(ns(1));
                        if delay>0 {std::thread::sleep(Duration::from_nanos(delay));}
                    }
                    let start=ns(1);
                    typed.set_owned(&0,val).unwrap();
                    rows.push(Op{due:if rate==0{start}else{due},start,end:ns(1)});
                }
                (rows,ns(3)-c)
            })
        }).collect::<Vec<_>>().into_iter().map(|h|h.join().unwrap()).collect::<Vec<_>>()
    });
    let total=threads*n;let end=rows.iter().map(|(v,_)|v.last().unwrap().end).max().unwrap();
    let start=if rate==0{rows.iter().map(|(v,_)|v[0].start).min().unwrap()}else{epoch};
    let elapsed=end-start;
    let half=start+if rate==0{elapsed/2}else{(total as u64*1_000_000_000/rate)/2};
    let mut last=0;let mut seq=vec![0;threads];
    drop(typed);drop(db);
    let file=std::fs::read(path.join("state.wal")).unwrap();
    assert_eq!(&file[..8],b"NZSTATE1");
    assert_eq!(file.len(),8+41*total);
    for frame in file[8..].chunks_exact(41) {
        assert_eq!(u64::from_le_bytes(frame[..8].try_into().unwrap()),21);
        assert_eq!(u64::from_le_bytes(frame[8..16].try_into().unwrap()),!21);
        let p=&frame[20..];assert_eq!(crc32fast::hash(p),u32::from_le_bytes(frame[16..20].try_into().unwrap()));
        assert_eq!(&p[..12],&[1,0,8,0,0,0,0,0,0,0,0,8]);assert_eq!(p[20],0);
        last=u64::from_le_bytes(p[12..20].try_into().unwrap());let id=last as usize/n;
        assert_eq!(seq[id],last as usize%n);seq[id]+=1;
    }
    assert_eq!(seq,vec![n;threads]);
    let reopened=WriteStore::open_with_shards(path,1).unwrap();
    reopened.read(&0u64.to_le_bytes(),|v|assert_eq!(v.unwrap(),last.to_le_bytes())).unwrap();
    let all:Vec<_>=rows.iter().flat_map(|(v,_)|v.iter().copied()).collect();let cpu:u64=rows.iter().map(|(_,c)|c).sum();
    println!("all,{total},{:.3},{:.2},{},{},{}",total as f64*1e9/elapsed as f64,cpu as f64/total as f64,
        p99(all.iter().map(|o|o.end-o.start).collect()),p99(all.iter().map(|o|o.start-o.due).collect()),
        p99(all.iter().map(|o|o.end-o.due).collect()));
    for (id,(v,_)) in rows.iter().enumerate(){
        let completed=v.iter().filter(|o|o.end<=half).count();
        println!("writer,{id},{completed},{},{},{:.2}",p99(v.iter().map(|o|o.end-o.start).collect()),
            p99(v.iter().map(|o|o.end-o.due).collect()),
            v.iter().map(|o|o.start-o.due).sum::<u64>() as f64/v.len() as f64);
    }
}
