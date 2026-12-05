mod record;
mod checked;
use record::{Record,decode,key,project};
use kevy_embedded::{Config,Store as Kevy};
use nazo_state::Store;
use std::{hint::black_box,sync::{Barrier,Mutex,atomic::{AtomicUsize,Ordering}},thread,time::Instant};
use serde_json::json;

const N:usize=65536;
const WORKERS:usize=4;
const CHUNK:usize=32;
const WINDOW:usize=256;
type Key=[u8;16];
#[repr(align(128))]
#[derive(Default)]
struct Channel { ready:AtomicUsize, done:AtomicUsize }
trait Db:Sync {
    type Taken;
    fn put_native(&self,k:Key,v:Record);
    fn put_wire(&self,k:Key,v:Vec<u8>);
    fn take(&self,k:&Key)->Self::Taken;
    fn absent(&self,k:&Key)->bool;
}
struct Original(Store<Key,Record>);
impl Db for Original {
    type Taken=Record;
    fn put_native(&self,k:Key,v:Record){assert!(self.0.insert(k,v).is_none());}
    fn put_wire(&self,k:Key,v:Vec<u8>){self.put_native(k,decode(&v));}
    fn take(&self,k:&Key)->Record{self.0.remove(k).unwrap()}
    fn absent(&self,k:&Key)->bool{self.0.read(k,|v|v.is_none())}
}
struct Bytes(Store<Key,Vec<u8>>);
impl Db for Bytes {
    type Taken=Vec<u8>;
    fn put_native(&self,k:Key,v:Record){self.put_wire(k,postcard::to_stdvec(&v).unwrap());}
    fn put_wire(&self,k:Key,v:Vec<u8>){assert!(self.0.insert(k,v).is_none());}
    fn take(&self,k:&Key)->Vec<u8>{self.0.remove(k).unwrap()}
    fn absent(&self,k:&Key)->bool{self.0.read(k,|v|v.is_none())}
}
impl Db for Kevy {
    type Taken=Vec<u8>;
    fn put_native(&self,k:Key,v:Record){self.put_wire(k,postcard::to_stdvec(&v).unwrap());}
    fn put_wire(&self,k:Key,v:Vec<u8>){self.set(&k,&v).unwrap();}
    fn take(&self,k:&Key)->Vec<u8>{self.getdel(k).unwrap().unwrap()}
    fn absent(&self,k:&Key)->bool{self.get_with(k,|v|v.is_none()).unwrap()}
}
struct ValidatedNazo(Store<Key,checked::CheckedRecord>);
impl Db for ValidatedNazo {
    type Taken=checked::CheckedRecord;
    fn put_native(&self,k:Key,v:Record){assert!(self.0.insert(k,checked::CheckedRecord::from_record(&v).unwrap()).is_none());}
    fn put_wire(&self,k:Key,v:Vec<u8>){assert!(self.0.insert(k,checked::CheckedRecord::from_bytes(v).unwrap()).is_none());}
    fn take(&self,k:&Key)->Self::Taken{self.0.remove(k).unwrap()}
    fn absent(&self,k:&Key)->bool{self.0.read(k,|v|v.is_none())}
}
struct ValidatedKevy(Kevy);
impl Db for ValidatedKevy {
    type Taken=Vec<u8>;
    fn put_native(&self,k:Key,v:Record){let b=checked::CheckedRecord::from_record(&v).unwrap();self.0.set(&k,b.as_bytes()).unwrap();}
    fn put_wire(&self,k:Key,v:Vec<u8>){let b=checked::CheckedRecord::from_bytes(v).unwrap();self.0.set(&k,b.as_bytes()).unwrap();}
    fn take(&self,k:&Key)->Self::Taken{self.0.getdel(k).unwrap().unwrap()}
    fn absent(&self,k:&Key)->bool{self.0.get_with(k,|v|v.is_none()).unwrap()}
}
#[derive(Default)]
struct Fold<'a>{v:u64,user:&'a str,flag:bool,labels:u64,counts:u64}
impl<'a> Fold<'a>{
    fn apply(&mut self,e:checked::Field<'a>){match e{
        checked::Field::Header{revision,user,consent}=>{self.v=revision;self.user=user;self.flag=consent;}
        checked::Field::Label(l)=>self.labels=record::field(self.labels,l),
        checked::Field::Count(k,v)=>self.counts=record::field(self.counts,k).rotate_left(9)^v as u64,
    }}
    fn finish(self)->u64{record::finish(self.v,self.user,self.flag,self.labels,self.counts)}
}
fn pin(core:usize) {
    unsafe {
        let mut mask:libc::cpu_set_t=std::mem::zeroed();
        libc::CPU_SET(core,&mut mask);
        assert_eq!(libc::sched_setaffinity(0,size_of_val(&mask),&mask),0);
    }
}
fn cpu()->u64 {
    unsafe {
        let mut t=libc::timespec{tv_sec:0,tv_nsec:0};
        assert_eq!(libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,&mut t),0);
        t.tv_sec as u64*1_000_000_000+t.tv_nsec as u64
    }
}
fn await_count(counter:&AtomicUsize,need:usize){
    while counter.load(Ordering::Acquire)<need {thread::yield_now();}
}
fn run<B,V>(db:B, materialize:impl Fn(B::Taken)->V+Sync, digest:impl Fn(&V)->u64+Sync,args:&[String])
where B:Db {
    let stream=args[2]=="stream";let wire=args[3]=="wire";
    let gates=args[4].parse::<usize>().unwrap();assert!(matches!(gates,0|1|2));
    let seed=args[5].parse().unwrap();
    let make=if args[7]=="wide" {Record::wide} else {Record::new};
    let pins:Vec<usize>=args[6].split(',').map(|s|s.parse().unwrap()).collect();
    assert_eq!(pins.len(),5);pin(pins[4]);
    let chan:[Channel;WORKERS]=std::array::from_fn(|_|Channel::default());
    let locks=[Mutex::new(()),Mutex::new(())];
    let ready=Barrier::new(WORKERS+1);let start=Barrier::new(WORKERS+1);let finish=Barrier::new(WORKERS+1);
    // Wire input represents buffers already owned by the ingress; generating the corpus
    // is separately timed. Native ingress constructs its native objects inside the clock.
    let prep=Instant::now();
    let mut buffers=if wire {
        (0..N).map(|i|postcard::to_stdvec(&make(i,seed)).unwrap()).collect::<Vec<_>>()
    }else{vec![]}.into_iter();
    let prep_ns=prep.elapsed().as_nanos();
    let (wall,cost,drain,prod,observed)=thread::scope(|scope|{
        let mut handles=Vec::new();
        for t in 0..WORKERS {
            let (db,materialize,digest,locks,ready,start,finish)=(&db,&materialize,&digest,&locks,&ready,&start,&finish);
            let c=&chan[t];let pc=pins[t];
            handles.push(scope.spawn(move||{
                pin(pc);ready.wait();start.wait();let mut sum=0u64;
                for off in (0..N/WORKERS).step_by(CHUNK){
                    if stream {await_count(&c.ready,off+CHUNK);}
                    for j in 0..CHUNK {
                        let id=(off/CHUNK*WORKERS+t)*CHUNK+j;
                        let value=materialize(db.take(&key(id,seed)));
                        sum=sum.wrapping_add(black_box(digest(&value)));
                        if gates==0 {drop(value);} else {
                            let _g=locks[t%gates].lock().unwrap();
                            drop(value);
                        }
                    }
                    if stream {c.done.store(off+CHUNK,Ordering::Release);}
                }
                finish.wait();sum
            }));
        }
        ready.wait();let c0=cpu();let begin=Instant::now();
        if stream{start.wait();}
        for (block,i) in (0..N).step_by(CHUNK).enumerate(){
            let t=block%WORKERS;
            let off=block/WORKERS*CHUNK;
            if stream {await_count(&chan[t].done,(off+CHUNK).saturating_sub(WINDOW));}
            for id in i..i+CHUNK {
                let k=key(id,seed);
                if wire {db.put_wire(k,buffers.next().unwrap());}
                else {db.put_native(k,make(id,seed));}
            }
            if stream {chan[t].ready.store(off+CHUNK,Ordering::Release);}
        }
        let producer=begin.elapsed().as_nanos();
        let drain_begin=Instant::now();
        if !stream {start.wait();}
        finish.wait();
        let wall=begin.elapsed().as_nanos();let cost=cpu()-c0;let drain=drain_begin.elapsed().as_nanos();
        (wall,cost,drain,producer,handles.into_iter().map(|h|h.join().unwrap()).collect::<Vec<_>>())
    });
    let mut expected=[0u64;WORKERS];
    for id in 0..N {
        let t=id/CHUNK%WORKERS;
        expected[t]=expected[t].wrapping_add(make(id,seed).digest());
        assert!(db.absent(&key(id,seed)));
    }
    assert_eq!(observed,expected);
    let end=Instant::now();drop(db);let close_ns=end.elapsed().as_nanos();
    println!("{}",json!({"arm":args[1],"shape":args[7],"schedule":args[2],"input":args[3],"gates":gates,"seed":seed,
        "n":N,"checked":N,"stream_limit":if stream {WINDOW*WORKERS}else{N},"wall_ns":wall,"producer_ns":prod,
        "after_last_write_ns":drain,"cpu_ns_op":cost as f64/N as f64,"input_gen_ns":prep_ns,"close_ns":close_ns,
        "ops_s":N as f64*1e9/wall as f64,"drain_ops_s":if stream{None}else{Some(N as f64*1e9/drain as f64)}}));
}
fn main(){
    let args:Vec<String>=std::env::args().collect();
    assert_eq!(args.len(),8);
    assert!(matches!(&*args[2],"burst"|"stream")&&matches!(&*args[3],"native"|"wire"));
    let bytes=||Bytes(Store::with_shards(0,8));
    let kevy=||Kevy::open(Config::default().with_shards(8).with_ttl_reaper_manual()).unwrap();
    match &*args[1] {
        "original"=>run(Original(Store::with_shards(0,8)),|v|v,Record::digest,&args),
        "nazo-owned"=>run(bytes(),|v|decode(&v),Record::digest,&args),
        "kevy-owned"=>run(kevy(),|v|decode(&v),Record::digest,&args),
        "nazo-view"=>run(bytes(),|v|v,|v|project(v).unwrap(),&args),
        "kevy-view"=>run(kevy(),|v|v,|v|project(v).unwrap(),&args),
        "nazo-checked"=>run(ValidatedNazo(Store::with_shards(0,8)),|v|v,|v|{let mut f=Fold::default();v.visit(|e|f.apply(e));f.finish()},&args),
        "kevy-checked"=>run(ValidatedKevy(kevy()),|v|v,|v|{let mut f=Fold::default();checked::scan(v,|e|f.apply(e)).unwrap();f.finish()},&args),
        _=>panic!("bad arm")
    }
}
