use std::hash::{BuildHasher,DefaultHasher,Hasher,RandomState,Hash};

struct LengthSeed {
    normal: RandomState,
    width: usize,
    after_prefix: DefaultHasher,
}
impl LengthSeed {
    fn new<K>(normal:RandomState)->Self {
        let width=std::mem::size_of::<K>();
        let mut after_prefix=normal.build_hasher();
        after_prefix.write_usize(width);
        Self{normal,width,after_prefix}
    }
}
struct Query {
    normal: RandomState,
    width: usize,
    current:DefaultHasher,
    fresh:bool,
}
impl Query {
    #[inline(always)]
    fn ready(&mut self)->&mut DefaultHasher {
        if self.fresh {self.current=self.normal.build_hasher();self.fresh=false;}
        &mut self.current
    }
}
macro_rules! forward_writes {
    ($($m:ident:$t:ty),*)=>{$(#[inline(always)] fn $m(&mut self,v:$t){self.ready().$m(v)})*}
}
impl Hasher for Query {
    #[inline(always)]
    fn finish(&self)->u64 {
        if self.fresh {self.normal.build_hasher().finish()} else {self.current.finish()}
    }
    #[inline(always)]
    fn write(&mut self,bytes:&[u8]) {
        let h=self.ready();
        let (words, tail)=bytes.as_chunks::<8>();
        for word in words { h.write_u64(u64::from_ne_bytes(*word)); }
        h.write(tail);
    }
    #[inline(always)]
    fn write_usize(&mut self,n:usize) {
        if self.fresh && n==self.width { self.fresh=false; }
        else { self.ready().write_usize(n); }
    }
    forward_writes!(write_u8:u8,write_u16:u16,write_u32:u32,write_u64:u64,write_u128:u128,
        write_isize:isize,write_i8:i8,write_i16:i16,write_i32:i32,write_i64:i64,write_i128:i128);
}
impl BuildHasher for LengthSeed {
    type Hasher=Query;
    #[inline(always)]
    fn build_hasher(&self)->Query { Query{normal:self.normal.clone(),width:self.width,current:self.after_prefix.clone(),fresh:true} }
    #[inline(always)]
    fn hash_one<T:Hash>(&self,x:T)->u64 {
        let mut h=self.build_hasher(); x.hash(&mut h); h.finish()
    }
}

fn main(){
 for size in [0usize,1,4,16,24,32] {
   let state=RandomState::new();
   let mut pre=state.build_hasher();pre.write_usize(size);
   let f=LengthSeed{normal:state.clone(),width:size,after_prefix:pre};
   for n in 0..260 {
     let v:Vec<_>=(0..n).map(|i|(i*31+n) as u8).collect();
     assert_eq!(state.hash_one(&v),f.hash_one(&v));
     assert_eq!(state.hash_one(std::str::from_utf8(&v).ok()),f.hash_one(std::str::from_utf8(&v).ok()));
     for prefix_len in 0..17 {
       let mut normal=state.build_hasher();let mut fast=f.build_hasher();
       normal.write(&v[..prefix_len.min(n)]);fast.write(&v[..prefix_len.min(n)]);
       normal.write(&v);fast.write(&v);normal.write_i16(-72);fast.write_i16(-72);
       assert_eq!(normal.finish(),fast.finish());
     }
   }
 }
 println!("PASS mixed slice lengths and stream offsets");
}
