// Experimental physical representation, substituted for Wide in the frozen parent.
enum Wide<const N: usize> {
    Inline { h: u32, bytes: [u8; 16] },
    Short { h: u32, key: [u8; 8], bytes: Box<[u8; N]> },
    Tail { h: u32, bytes: Box<[u8]> },
}
const WIDE_SHIFT: u32 = 12;
const WIDE_ESCAPE: u32 = u32::MAX >> WIDE_SHIFT;
impl<const N: usize> Wide<N> {
    fn head(&self) -> u32 { match self { Self::Inline{h,..}|Self::Short{h,..}|Self::Tail{h,..} => *h } }
    fn head_mut(&mut self) -> &mut u32 { match self { Self::Inline{h,..}|Self::Short{h,..}|Self::Tail{h,..} => h } }
    fn len(&self) -> usize { ((self.head() >> 5) & 127) as usize }
    fn key_len(&self) -> usize { (self.head() & 31) as usize }
    fn spill(k: &[u8],v: &[u8],h:u32)->Self {
        if k.len()<=8 {
            let mut bytes=Box::new([0;N]);bytes[..v.len()].copy_from_slice(v);
            let mut key=[0;8];key[..k.len()].copy_from_slice(k);Self::Short{h,key,bytes}
        } else {
            let mut bytes=vec![0;N+k.len()];bytes[..v.len()].copy_from_slice(v);bytes[N..].copy_from_slice(k);
            Self::Tail{h,bytes:bytes.into_boxed_slice()}
        }
    }
}
impl<const N:usize> Storage for Wide<N> {
    fn new(k:&[u8],v:&[u8])->Self {
        let h=k.len() as u32|((v.len() as u32)<<5);
        if k.len()+v.len()<=16 { let mut bytes=[0;16];bytes[..k.len()].copy_from_slice(k);bytes[k.len()..k.len()+v.len()].copy_from_slice(v);Self::Inline{h,bytes} } else {Self::spill(k,v,h)}
    }
    fn key(&self)->&[u8] {let k=self.key_len();match self {Self::Inline{bytes,..}=>&bytes[..k],Self::Short{key,..}=>&key[..k],Self::Tail{bytes,..}=>&bytes[N..]}}
    fn value(&self)->&[u8] {let v=self.len(); match self {Self::Inline{bytes,..}=>&bytes[self.key_len()..][..v],Self::Short{bytes,..}=>&bytes[..v],Self::Tail{bytes,..}=>&bytes[..v]}}
    fn value_mut(&mut self)->&mut [u8] {let v=self.len();let k=self.key_len(); match self {Self::Inline{bytes,..}=>&mut bytes[k..][..v],Self::Short{bytes,..}=>&mut bytes[..v],Self::Tail{bytes,..}=>&mut bytes[..v]}}
}
impl<const N:usize> Body for Wide<N> {
    const DEADLINE_LIMIT:u32=WIDE_ESCAPE-1;
    fn overwrite(&mut self,v:&[u8]){
        let k=self.key_len();let next=(self.head()&!(127<<5))|((v.len()as u32)<<5);
        match self {
            Self::Inline{bytes,..} => if let Some(dst)=bytes[k..].get_mut(..v.len()){dst.copy_from_slice(v)} else { *self=Self::spill(&bytes[..k],v,next);return },
            Self::Short{bytes,..}=>bytes[..v.len()].copy_from_slice(v),
            Self::Tail{bytes,..}=>bytes[..v.len()].copy_from_slice(v),
        }
        *self.head_mut()=next;
    }
    fn into_value(self)->Vec<u8>{
        let n=self.len();let k=self.key_len();let mut bytes=match self {Self::Inline{bytes,..}=>return bytes[k..][..n].to_vec(),Self::Short{bytes,..}=>{let slice:Box<[u8]>=bytes;slice.into_vec()},Self::Tail{bytes,..}=>bytes.into_vec()};bytes.truncate(n);bytes
    }
    fn matches(&self,k:&[u8],_:u8)->bool {super::key_eq(self.key(),k)}
    fn stored_deadline(&self)->u32{match self.head() >> WIDE_SHIFT {0=>PERMANENT,WIDE_ESCAPE=>BY_KEY,n=>n-1}}
    fn set_stored_deadline(&mut self,id:u32){let tag=match id{PERMANENT=>0,BY_KEY=>WIDE_ESCAPE,n=>n+1};*self.head_mut()=(self.head()&((1<<WIDE_SHIFT)-1))|(tag<<WIDE_SHIFT);}
}
