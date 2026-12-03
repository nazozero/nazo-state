#[repr(transparent)]
struct Depth<const D:u8>(Vec<u8>);
impl<const D:u8> Depth<D>{
    #[inline(always)]
    fn consume(bytes:&[u8])->u64{
        let mut m=bytes.len() as u64;
        if D>=1 {m^=u64::from(bytes[0])<<20;}
        if D>=2 {m^=u64::from(bytes[bytes.len()-1])<<28;}
        m
    }
}
impl<const D:u8> Value for Depth<D>{
    fn seeded(i:usize,seed:u64)->Self{
        let mut x=(i as u64^seed)|1;
        let size:usize=std::env::var("VALUE_BYTES").unwrap().parse().unwrap();
        Self((0..size).map(|_|next(&mut x) as u8).collect())
    }
    fn marker(&self)->u64{Self::consume(&self.0)}
    fn from_wire(raw:&[u8])->u64{Self::consume(raw)}
    fn store(&self,db:&Kevy,k:&Key){db.set(k,&self.0).unwrap();}
}
