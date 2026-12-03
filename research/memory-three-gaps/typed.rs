use std::hash::{BuildHasher,DefaultHasher,Hasher,RandomState,Hash};

struct LengthSeed<K> {
    normal: RandomState,
    key_type: std::marker::PhantomData<fn()->K>,
    after_prefix: DefaultHasher,
}
impl<K> LengthSeed<K> {
    fn new(normal:RandomState)->Self {
        let width=std::mem::size_of::<K>();
        let mut after_prefix=normal.build_hasher();
        after_prefix.write_usize(width);
        Self{normal,key_type:std::marker::PhantomData,after_prefix}
    }
}
struct Query<K> {
    normal: RandomState,
    key_type: std::marker::PhantomData<fn()->K>,
    current:DefaultHasher,
    fresh:bool,
}
impl<K> Query<K> {
    #[inline(always)]
    fn ready(&mut self)->&mut DefaultHasher {
        if self.fresh {self.current=self.normal.build_hasher();self.fresh=false;}
        &mut self.current
    }
}
macro_rules! forward_writes {
    ($($m:ident:$t:ty),*)=>{$(#[inline(always)] fn $m(&mut self,v:$t){self.ready().$m(v)})*}
}
impl<K> Hasher for Query<K> {
    #[inline(always)]
    fn finish(&self)->u64 {
        if self.fresh {self.normal.build_hasher().finish()} else {self.current.finish()}
    }
    #[inline(always)]
    fn write(&mut self,bytes:&[u8]) { self.ready().write(bytes); }
    #[inline(always)]
    fn write_usize(&mut self,n:usize) {
        if self.fresh && n==std::mem::size_of::<K>() { self.fresh=false; }
        else { self.ready().write_usize(n); }
    }
    forward_writes!(write_u8:u8,write_u16:u16,write_u32:u32,write_u64:u64,write_u128:u128,
        write_isize:isize,write_i8:i8,write_i16:i16,write_i32:i32,write_i64:i64,write_i128:i128);
}
impl<K> BuildHasher for LengthSeed<K> {
    type Hasher=Query<K>;
    #[inline(always)]
    fn build_hasher(&self)->Query<K> { Query{normal:self.normal.clone(),key_type:std::marker::PhantomData,current:self.after_prefix.clone(),fresh:true} }
    #[inline(always)]
    fn hash_one<T:Hash>(&self,x:T)->u64 {
        let mut h=self.build_hasher(); x.hash(&mut h); h.finish()
    }
}
