// Prefix stays in the bucket. External owners reserve their last four bytes
// for length / expiry; an inline owner uses bytes 12..16 for the same word.
struct Wide<const M:usize> { key:[u8;16], data:Option<Box<[u8;M]>> }
const WIDE_SHIFT:u32=12;
const WIDE_ESCAPE:u32=u32::MAX>>WIDE_SHIFT;
impl<const M:usize> Wide<M>{
    fn header(&self)->u32 {
        let b=match &self.data {Some(p)=>&p[M-4..],None=>&self.key[12..]};
        u32::from_ne_bytes(b.try_into().unwrap())
    }
    fn set_header(&mut self,h:u32){match &mut self.data {Some(p)=>p[M-4..].copy_from_slice(&h.to_ne_bytes()),None=>self.key[12..].copy_from_slice(&h.to_ne_bytes())}}
    fn len(&self)->usize{((self.header()>>5)&127)as usize}
}
impl<const M:usize> Storage for Wide<M>{
    fn new(k:&[u8],v:&[u8])->Self{
        let mut key=[0;16];key[..k.len()].copy_from_slice(k);
        let data=if k.len()+v.len()<=12{key[k.len()..][..v.len()].copy_from_slice(v);None}else{let mut bytes=Box::new([0;M]);bytes[..v.len()].copy_from_slice(v);Some(bytes)};
        let mut row=Self{key,data};row.set_header(k.len() as u32|((v.len()as u32)<<5));row
    }
    fn key(&self)->&[u8]{&self.key[..(self.header()&31)as usize]}
    fn value(&self)->&[u8]{let h=self.header();let n=((h>>5)&127)as usize;match &self.data{Some(v)=>&v[..n],None=>&self.key[(h&31)as usize..][..n]}}
    fn value_mut(&mut self)->&mut[u8]{let h=self.header();let n=((h>>5)&127)as usize;match &mut self.data{Some(v)=>&mut v[..n],None=>&mut self.key[(h&31)as usize..][..n]}}
}
impl<const M:usize> Body for Wide<M>{
    const DEADLINE_LIMIT:u32=WIDE_ESCAPE-1;
    fn matches(&self,k:&[u8],_:u8)->bool{self.key.get(..k.len())==Some(k) && (self.header()&31) as usize==k.len()}
    fn overwrite(&mut self,v:&[u8]){
        let old=self.header();let k=(old&31)as usize;
        match &mut self.data {Some(bytes)=>bytes[..v.len()].copy_from_slice(v),None if k+v.len()<=12=>self.key[k..][..v.len()].copy_from_slice(v),None=>{let mut p=Box::new([0;M]);p[..v.len()].copy_from_slice(v);self.data=Some(p);}}
        self.set_header((old&!(127<<5))|((v.len()as u32)<<5));
    }
    fn into_value(self)->Vec<u8>{let h=self.header();let n=((h>>5)&127)as usize;match self.data{Some(p)=>{let a:Box<[u8]>=p;let mut v=a.into_vec();v.truncate(n);v},None=>self.key[(h&31)as usize..][..n].to_vec()}}
    fn stored_deadline(&self)->u32{match self.header()>>WIDE_SHIFT{0=>PERMANENT,WIDE_ESCAPE=>BY_KEY,n=>n-1}}
    fn set_stored_deadline(&mut self,id:u32){let tag=match id{PERMANENT=>0,BY_KEY=>WIDE_ESCAPE,n=>n+1};self.set_header((self.header()&((1<<WIDE_SHIFT)-1))|(tag<<WIDE_SHIFT))}
}
