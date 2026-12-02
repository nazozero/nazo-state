use nazo_state::Store;
use std::time::{Duration,Instant};
unsafe extern "C" { fn start_calls(); fn stop_calls()->u64; }
fn main(){
    let lazy=std::env::args().nth(1).unwrap()=="lazy";
    let db=Store::<usize,u64>::with_shards(128,16);
    let now=Instant::now();
    let past=now-Duration::from_secs(32);
    let future=now+Duration::from_secs(1800);
    for arity in [1,2,8,64] {
        for scenario in ["absent","permanent","finite","expired","last_finite","mixed"] {
            let mut live=0usize;
            let mut timed=false;
            for i in 0..arity {
                let state=match scenario {
                    "absent"=>0,"permanent"=>1,"finite"=>2,"expired"=>3,
                    "last_finite" if i+1==arity=>2,"last_finite"=>1,
                    _=>i%4,
                };
                match state {
                    0=>{},1=>{db.insert(i,i as u64);},
                    2=>{db.insert_until(i,i as u64,future);},
                    _=>{db.insert_until(i,i as u64,past);},
                }
                timed|=state>=2;
                live+=usize::from(matches!(state,1|2));
            }
            let keys=(0..arity).rev().collect();
            unsafe { start_calls() };
            let result=db.remove_many_owned(keys).unwrap();
            let calls=unsafe { stop_calls() };
            assert_eq!(result,live);
            assert_eq!(calls, u64::from(!lazy || timed));
            for i in 0..arity { assert!(db.read(&i, |v|v.is_none())); }
            println!("{arity},{scenario},{live},{calls}");
        }
    }
    unsafe { start_calls(); }
    assert_eq!(db.remove_many_owned(Vec::new()).unwrap(),0);
    assert_eq!(unsafe { stop_calls() },0);
}
