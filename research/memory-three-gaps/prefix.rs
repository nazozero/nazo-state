use std::hash::Hasher;
struct Prefix {
    stock: RandomState,
    width: usize,
    after_width: DefaultHasher,
}
impl Prefix {
    fn for_key<K>(stock:RandomState) -> Self {
        let width=std::mem::size_of::<K>();
        let mut after_width=stock.build_hasher();
        after_width.write_usize(width);
        Self{stock,width,after_width}
    }
}
struct PrefixQuery<'a> {
    builder:&'a Prefix,
    active:Option<DefaultHasher>,
}
impl PrefixQuery<'_> {
    #[inline(always)]
    fn normal(&mut self)->&mut DefaultHasher {
        self.active.get_or_insert_with(||self.builder.stock.build_hasher())
    }
}
macro_rules! forward_int {
    ($($method:ident: $integer:ty),*) => {$(#[inline(always)] fn $method(&mut self, v:$integer){self.normal().$method(v)})*}
}
impl Hasher for PrefixQuery<'_> {
    #[inline(always)]
    fn finish(&self)->u64 {
        self.active.as_ref().map(Hasher::finish).unwrap_or_else(||self.builder.stock.build_hasher().finish())
    }
    #[inline(always)]
    fn write(&mut self,bytes:&[u8]) { self.normal().write(bytes) }
    #[inline(always)]
    fn write_usize(&mut self,n:usize) {
        if self.active.is_none() && n==self.builder.width {
            self.active=Some(self.builder.after_width.clone());
        } else {
            self.normal().write_usize(n)
        }
    }
    forward_int!(write_u8:u8,write_i8:i8,write_u16:u16,write_i16:i16,write_u32:u32,write_i32:i32,
                 write_u64:u64,write_i64:i64,write_u128:u128,write_i128:i128,write_isize:isize);
}
impl BuildHasher for Prefix {
    type Hasher=DefaultHasher;
    fn build_hasher(&self)->DefaultHasher { self.stock.build_hasher() }
    #[inline(always)]
    fn hash_one<T:Hash>(&self,key:T)->u64 {
        let mut q=PrefixQuery{builder:self,active:None};
        key.hash(&mut q);
        q.finish()
    }
}
fn prefix_build()->Prefix {
    let stock=RandomState::new();
    let cached=Prefix::for_key::<Key>(stock.clone());
    fn check<T:Hash>(key:T,stock:&RandomState,cached:&Prefix) {
        assert_eq!(stock.hash_one(&key),cached.hash_one(&key));
    }
    struct Stream(usize);
    impl Hash for Stream {
        fn hash<H:Hasher>(&self,s:&mut H) {
            let f=s.finish(); s.write_usize(self.0);s.write_u64(f);s.write_usize(self.0);s.write_u128(123);
            s.write(&[]);s.write_i16(-3);s.write_i8(-1);s.write_isize(-272);s.write_i128(-25);
        }
    }
    for i in 0..1024 {
        check(key(i),&stock,&cached);check(i as u64,&stock,&cached);check(i.to_string(),&stock,&cached);
        check(("some data",i),&stock,&cached); check(&key(i)[..i%17],&stock,&cached);check(Stream(i%31),&stock,&cached);
    }
    cached
}
