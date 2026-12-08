//! One open-addressed table per shard. Slot fingerprints live in the table;
//! the hash is recomputed from the stored key only for resizing. Captures
//! retain a shard table, so the first dirty write may copy its entire extent.
use super::{Entry,RandomState,Row,hash,record::Record};
use hashbrown::{HashTable,hash_table::Entry as Bucket};
use std::sync::Arc;

#[derive(Clone,Default)]
struct Table { entries:HashTable<Record>, first:u64 }
impl Table {
    fn note(&mut self,old:u64,new:u64) {
        if old!=0 && old==self.first && (new==0 || new>old) {
            self.first=self.entries.iter().map(|r|r.view().deadline).filter(|&d|d!=0).min().unwrap_or(0);
        } else if new!=0 && (self.first==0 || new<self.first) {self.first=new;}
    }
    fn trim(&mut self,seed:&RandomState) {
        if self.entries.capacity()>=64 && self.entries.len()<self.entries.capacity()/4 {
            self.entries.shrink_to_fit(|r|hash(seed,r.key()));
        }
    }
}
#[derive(Clone)]
pub(crate) struct Index { root:Option<Arc<Table>>, seed:RandomState }
impl Index {
    pub(crate) fn new(seed:&RandomState)->Self {Self {root:None,seed:seed.clone()}}

    pub(crate) fn peek(&self,key:&[u8],h:u64)->Option<Entry<'_>> {
        self.root.as_ref()?.entries.find(h,|r|r.key()==key).map(Record::view)
    }
    pub(crate) fn put(&mut self,key:&[u8],h:u64,row:Row)->Option<Row> {
        let table=Arc::make_mut(self.root.get_or_insert_with(Arc::default));
        let new=row.deadline;
        let (old,retired)=match table.entries.entry(h,|r|r.key()==key,|r|hash(&self.seed,r.key())) {
            Bucket::Vacant(e)=>{e.insert(Record::new(key,row));(0,None)}
            Bucket::Occupied(mut e)=>{
                let old=e.get().view().deadline;
                (old,e.get_mut().replace(row))
            }
        };
        table.note(old,new);
        retired
    }
    pub(crate) fn remove(&mut self,key:&[u8],h:u64)->Option<Row> {
        let root=self.root.as_mut()?;
        if Arc::strong_count(root)>1 && root.entries.find(h,|r|r.key()==key).is_none(){return None;}
        let t=Arc::make_mut(root);
        let (r,_)=t.entries.find_entry(h,|r|r.key()==key).ok()?.remove();
        let row=r.retire();
        if t.entries.is_empty() {self.root=None;} else {t.note(row.deadline,0);t.trim(&self.seed);}
        Some(row)
    }
    pub(crate) fn patch(&mut self,key:&[u8],h:u64,offset:usize,bytes:&[u8])->bool {
        let Some(root)=self.root.as_mut() else {return false;};
        Arc::make_mut(root).entries.find_mut(h,|r|r.key()==key).is_some_and(|r|r.patch(offset,bytes))
    }
    pub(crate) fn set_deadline(&mut self,key:&[u8],h:u64,at:u64)->bool {
        let Some(root)=self.root.as_mut() else {return false;};
        let table=Arc::make_mut(root);
        let Some(r)=table.entries.find_mut(h,|r|r.key()==key) else {return false;};
        let old=r.view().deadline;
        r.set_deadline(at);
        table.note(old,at);
        true
    }
    pub(crate) fn scan(&self,mut visit:impl FnMut(&[u8],Entry<'_>)) {
        if let Some(table)=&self.root {
            for r in &table.entries {visit(r.key(),r.view());}
        }
    }
    pub(crate) fn expire(&mut self,now:u64,limit:usize)->usize {
        let Some(root)=self.root.as_mut() else {return 0;};
        if limit==0 || root.first==0 || root.first>now {return 0;}
        let t=Arc::make_mut(root);
        let mut removed=0;
        t.entries.retain(|r|{
            let d=r.view().deadline;
            if removed<limit && d!=0 && d<=now {removed+=1;false} else {true}
        });
        if t.entries.is_empty(){self.root=None;}else{t.note(t.first,0);t.trim(&self.seed);}
        removed
    }
}
