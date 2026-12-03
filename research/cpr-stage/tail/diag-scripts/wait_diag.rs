//! Saturated diagnostic build: per-thread fixed event buffers, flushed after work.
use std::{cell::RefCell,sync::OnceLock,time::Instant};
static ORIGIN:OnceLock<Instant>=OnceLock::new();
const CAP:usize=65536;
#[derive(Clone,Copy)]
pub struct Event {kind:&'static str,worker:i32,epoch:i32,op:i32,logical:u64,checkpoint:u64,shard:i32,start:u64,end:u64}
struct State {events:Vec<Event>,worker:i32,epoch:i32,op:i32,logical:u64,checkpoint:u64,next_checkpoint:u64,dropped:u64}
thread_local! {static STATE:RefCell<State>=RefCell::new(State{events:Vec::with_capacity(CAP),worker:-1,epoch:-1,op:-1,logical:0,checkpoint:0,next_checkpoint:0,dropped:0});}
pub fn init(){ORIGIN.get_or_init(Instant::now);prepare();}
pub fn prepare(){STATE.with(|_|{});}
pub fn stamp()->u64 {Instant::now().duration_since(*ORIGIN.get().expect("diagnostic init")).as_nanos() as u64}
fn push(kind:&'static str,shard:i32,start:u64,end:u64){STATE.with(|x|{let mut s=x.borrow_mut();if s.events.len()==CAP{s.dropped+=1;return;}let e=Event{kind,worker:s.worker,epoch:s.epoch,op:s.op,logical:s.logical,checkpoint:s.checkpoint,shard,start,end};s.events.push(e);});}
pub fn event(kind:&'static str,shard:i32,start:u64,end:u64){push(kind,shard,start,end)}
pub fn set_op(worker:usize,epoch:usize,op:usize,logical:u64){STATE.with(|x|{let mut s=x.borrow_mut();s.worker=worker as i32;s.epoch=epoch as i32;s.op=op as i32;s.logical=logical;});}
pub fn clear_op(){STATE.with(|x|x.borrow_mut().op=-1);}
pub fn has_op()->bool{STATE.with(|x|x.borrow().op>=0)}
pub fn set_saver_epoch(epoch:i32){STATE.with(|x|{let mut s=x.borrow_mut();s.worker=-1;s.epoch=epoch;});}
pub fn begin_checkpoint(){STATE.with(|x|{let mut s=x.borrow_mut();s.next_checkpoint+=1;s.checkpoint=s.next_checkpoint;});let t=stamp();event("compact_begin",-1,t,t);}
pub fn end_checkpoint(){let t=stamp();event("compact_return",-1,t,t);STATE.with(|x|x.borrow_mut().checkpoint=0);}
pub fn take()->(Vec<Event>,u64){STATE.with(|x|{let mut s=x.borrow_mut();let v=std::mem::take(&mut s.events);let n=std::mem::take(&mut s.dropped);(v,n)})}
pub fn emit(lane:&str,data:(Vec<Event>,u64)){
    for e in data.0 {eprintln!("{{\"lane\":\"{}\",\"kind\":\"{}\",\"worker\":{},\"epoch\":{},\"op\":{},\"logical\":{},\"checkpoint\":{},\"shard\":{},\"start_ns\":{},\"end_ns\":{}}}",lane,e.kind,e.worker,e.epoch,e.op,e.logical,e.checkpoint,e.shard,e.start,e.end);}
    eprintln!("{{\"lane\":\"{}\",\"kind\":\"dropped\",\"count\":{}}}",lane,data.1);
}
