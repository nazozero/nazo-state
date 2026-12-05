//! Application-level owned record. The engine only moves this value.
use crate::record::Record;
use serde::de::{Deserializer as _, Error as _, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;
use std::fmt;

pub struct CheckedRecord(Vec<u8>);

#[derive(Debug, PartialEq)]
pub enum Field<'a> {
    Header { revision: u64, user: &'a str, consent: bool },
    Label(&'a str),
    Count(&'a str, i64),
}

impl CheckedRecord {
    pub fn from_record(record: &Record) -> Result<Self, postcard::Error> {
        postcard::to_stdvec(record).map(Self)
    }

    /// Validate the entire external buffer before making it eligible for storage.
    /// A rejected buffer is returned intact.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self,(Vec<u8>,postcard::Error)> {
        match scan(&bytes, |_| {}) {
            Ok(()) => Ok(Self(bytes)), Err(err) => Err((bytes,err)),
        }
    }

    pub fn as_bytes(&self) -> &[u8] { &self.0 }

    /// Strings borrowed by the caller live as long as this owned value.
    pub fn visit<'a>(&'a self, f: impl FnMut(Field<'a>)) {
        scan(&self.0,f).expect("validated immutable record");
    }
}

// Postcard encodes struct fields in declaration order without field names.
// Use the normal Serde implementations for all primitives, lengths and UTF-8.
// External bytes are validated with an empty visitor before business callbacks.
pub(crate) fn scan<'a>(bytes:&'a [u8], mut f:impl FnMut(Field<'a>))->Result<(),postcard::Error>{
    let mut d=postcard::Deserializer::from_bytes(bytes);
    let (revision,user,consent)=<(u64,&str,bool)>::deserialize(&mut d)?;
    f(Field::Header{revision,user,consent});
    struct Fields<'f,F>(&'f mut F);
    impl<'de,F:FnMut(Field<'de>)> Visitor<'de> for Fields<'_,F>{
        type Value=();
        fn expecting(&self,w:&mut fmt::Formatter<'_>)->fmt::Result {
            w.write_str("UTF-8 labels or a sorted map of unique count keys")
        }
        fn visit_seq<A:SeqAccess<'de>>(self,mut seq:A)->Result<(),A::Error>{
            while let Some(v)=seq.next_element::<&'de str>()? {(self.0)(Field::Label(v));}
            Ok(())
        }
        fn visit_map<A:MapAccess<'de>>(self,mut map:A)->Result<(),A::Error>{
            let mut prev=None;
            while let Some(k)=map.next_key::<&'de str>()? {
                if prev.is_some_and(|p|p>=k){return Err(A::Error::custom("noncanonical map"));}
                (self.0)(Field::Count(k,map.next_value::<i64>()?));prev=Some(k);
            }
            Ok(())
        }
    }
    (&mut d).deserialize_seq(Fields(&mut f))?;
    (&mut d).deserialize_map(Fields(&mut f))?;
    if !d.finalize()?.is_empty(){return Err(postcard::Error::DeserializeBadEncoding);}
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazo_state::Store;

    #[test]
    fn borrowed_events_rebuild_every_field_without_changing_the_bytes() {
        for id in 0..64 {
            let r=Record::wide(id,317);
            let b=postcard::to_stdvec(&r).unwrap();let before=b.as_ptr();
            let checked=CheckedRecord::from_bytes(b).unwrap();
            let store=Store::new();store.insert(id,checked);
            let value=store.remove(&id).unwrap();
            assert_eq!(value.as_bytes().as_ptr(), before);
            let mut restored=Record {revision:0,user:String::new(),consent:false,labels:vec![],counts:Default::default()};
            let mut borrowed=None;
            value.visit(|ev|match ev {
                Field::Header{revision,user,consent}=>{restored.revision=revision;restored.consent=consent;restored.user=user.into();borrowed=Some(user);}
                Field::Label(l)=>restored.labels.push(l.into()),
                Field::Count(k,v)=>{assert!(restored.counts.insert(k.into(),v).is_none());},
            });
            assert_eq!(r,restored);
            assert!(value.as_bytes().as_ptr_range().contains(&borrowed.unwrap().as_ptr()));
        }
    }

    #[test]
    fn bad_ingress_never_replaces_a_live_key() {
        let good=Record::new(1,321);let bytes=postcard::to_stdvec(&good).unwrap();
        let store=Store::new();store.insert(1,CheckedRecord::from_record(&good).unwrap());
        let duplicate=postcard::to_stdvec(&(0u64,"a",true,Vec::<String>::new(),vec![("a",1i64),("a",2)])).unwrap();
        let bad_utf8=vec![0,1,255,0,0,0];let mut trailing=bytes.clone();trailing.push(0);
        let buffers=(0..bytes.len()).map(|i|bytes[..i].to_vec()).chain([duplicate,bad_utf8,trailing]);
        for b in buffers {
            let want=b.clone();let result=CheckedRecord::from_bytes(b).map(|v|store.insert(1,v));
            let Err((bad,_))=result else{panic!("invalid record accepted")};assert_eq!(want,bad);
        }
        assert_eq!(store.remove(&1).unwrap().as_bytes(),bytes);
    }
}
