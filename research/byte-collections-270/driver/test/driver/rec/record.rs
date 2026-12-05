use serde::{Deserialize, Deserializer, Serialize};
use serde::de::{MapAccess, SeqAccess, Visitor, Error};
use std::{collections::BTreeMap, fmt};

pub fn mix(mut x:u64)->u64 {
    x=(x^(x>>30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x=(x^(x>>27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x^(x>>31)
}
pub fn key(i:usize, seed:u64)->[u8;16] {
    let mut k=[0;16];
    k[..8].copy_from_slice(&mix(seed^(i as u64)).to_le_bytes());
    k[8..].copy_from_slice(&mix(seed.wrapping_add(i as u64)).to_le_bytes());
    k
}
#[derive(Debug,PartialEq,Serialize,Deserialize)]
pub struct Record {
    pub revision:u64, pub user:String, pub consent:bool, pub labels:Vec<String>, pub counts:BTreeMap<String,i64>,
}
impl Record {
    pub fn new(i:usize,seed:u64)->Self {
        let v=mix(seed.wrapping_add(i as u64));
        Self { revision:v,user:format!("访客-{v}"),consent:v&1==0,
            labels:vec!["汉字".into(),"profile".into()],
            counts:BTreeMap::from([("views".into(),(v%127) as i64),("edits".into(),18)]) }
    }
    pub fn wide(i:usize,seed:u64)->Self {
        let mut r=Self::new(i,seed);let v=r.revision;
        for j in 0..(v as usize%25) {
            let x=mix(v.wrapping_add(j as u64));
            r.labels.push(format!("label/{j}/{x:016x}/{}", "页".repeat(1+(x as usize%12))));
            r.counts.insert(format!("sku-{j:02}-{x:016x}"),x as i64);
        }
        r
    }
    pub fn digest(&self)->u64 {
        let labels=self.labels.iter().fold(0,|a,v|field(a,v));
        let counts=self.counts.iter().fold(0,|a,(k,v)|field(a,k).rotate_left(9)^*v as u64);
        finish(self.revision,&self.user,self.consent,labels,counts)
    }
}
#[inline]
pub(crate) fn field(a:u64,v:&str)->u64 {
    v.bytes().fold(a.rotate_left(13)^v.len() as u64,|h,b|(h^b as u64).wrapping_mul(0x100000001b3))
}
#[inline]
pub(crate) fn finish(v:u64,user:&str,flag:bool,labels:u64,counts:u64)->u64 {
    field(v,user).rotate_left(7)^u64::from(flag)^labels.rotate_left(17)^counts.rotate_left(37)
}
#[derive(Deserialize)]
struct View<'a> {revision:u64,user:&'a str,consent:bool,labels:Labels,counts:Counts}
struct Labels(u64);
struct Counts(u64);
impl<'de> Deserialize<'de> for Labels {
    fn deserialize<D:Deserializer<'de>>(d:D)->Result<Self,D::Error> {
        struct Scan;
        impl<'de> Visitor<'de> for Scan {
            type Value=Labels;
            fn expecting(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{f.write_str("UTF-8 labels")}
            fn visit_seq<A:SeqAccess<'de>>(self,mut seq:A)->Result<Labels,A::Error>{
                let mut sum=0;
                while let Some(v)=seq.next_element::<&'de str>()? {sum=field(sum,v);}
                Ok(Labels(sum))
            }
        }
        d.deserialize_seq(Scan)
    }
}
impl<'de> Deserialize<'de> for Counts {
    fn deserialize<D:Deserializer<'de>>(d:D)->Result<Self,D::Error>{
        struct Scan;
        impl<'de> Visitor<'de> for Scan {
            type Value=Counts;
            fn expecting(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{f.write_str("ordered unique count keys")}
            fn visit_map<A:MapAccess<'de>>(self,mut map:A)->Result<Counts,A::Error>{
                let mut sum=0;
                let mut prev:Option<&'de str>=None;
                while let Some(k)=map.next_key::<&'de str>()? {
                    if prev.is_some_and(|p|p>=k){return Err(A::Error::custom("noncanonical count map"));}
                    let v=map.next_value::<i64>()?;
                    sum=field(sum,k).rotate_left(9)^v as u64;
                    prev=Some(k);
                }
                Ok(Counts(sum))
            }
        }
        d.deserialize_map(Scan)
    }
}
pub fn project(bytes:&[u8])->Result<u64,postcard::Error>{
    let (v,tail)=postcard::take_from_bytes::<View<'_>>(bytes)?;
    if !tail.is_empty(){return Err(postcard::Error::DeserializeBadEncoding);}
    Ok(finish(v.revision,v.user,v.consent,v.labels.0,v.counts.0))
}
pub fn decode(bytes:&[u8])->Record {
    let (v,tail)=postcard::take_from_bytes(bytes).unwrap();
    assert!(tail.is_empty());v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_fields_and_wire_errors() {
        for i in 0..128 {
            let mut x=Record::new(i,17513);
            if i%2==0{x.labels.clear();}
            if i%3==0{x.counts.clear();}
            if i%5==0{x.counts.insert("多字节".into(),i64::MIN);}
            if i%7==0{x.user.clear();}
            let mut b=postcard::to_stdvec(&x).unwrap();
            assert_eq!(decode(&b),x);assert_eq!(project(&b),Ok(x.digest()));
            for n in 0..b.len(){assert!(project(&b[..n]).is_err());}
            b.push(0);assert!(project(&b).is_err());
        }
    }
}
