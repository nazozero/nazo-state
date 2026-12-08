//! Small shards own a single hash page. A populated shard replaces it with a
//! direct 32-page directory. Snapshots share the directory as well as individual pages.
use crate::{Entry, index::{Row,Value}};
use hashbrown::{HashTable, hash_table::Entry as Bucket};
use std::sync::Arc;

const COUNT:usize=32;
const SPLIT:usize=96;
type Directory=[Option<Arc<Page>>;COUNT];

#[cfg(not(feature="packed-cells"))]
#[derive(Clone)]
struct Record { key:Value, row:Row }
#[cfg(not(feature="packed-cells"))]
impl Record {
    fn new(key:&[u8],row:Row)->Self {Self {key:Value::from_slice(key),row}}
    fn key(&self)->&[u8] {self.key.bytes()}
    fn view(&self)->Entry<'_> {self.row.view()}
    fn replace(&mut self,row:Row)->Option<Row> {Some(std::mem::replace(&mut self.row,row))}
    fn retire(self)->Row {self.row}
    fn set_deadline(&mut self,d:u64) {self.row.deadline=d;}
    fn patch(&mut self,offset:usize,v:&[u8])->bool {self.row.value.patch(offset,v)}
}

#[cfg(feature="packed-cells")]
#[derive(Clone)]
enum Record {
    // end's high bit denotes an eight-byte deadline following the payload.
    Inline {split:u8,end:u8,data:[u8;21]},
    External(Arc<(Value,Row)>),
}
#[cfg(feature="packed-cells")]
impl Record {
    fn inline(key:&[u8],value:&[u8],deadline:u64)->Option<Self> {
        let end=key.len().checked_add(value.len())?;
        let cap=if deadline==0 {21} else {13};
        if end>cap {return None;}
        let mut data=[0;21];
        data[..key.len()].copy_from_slice(key);
        data[key.len()..end].copy_from_slice(value);
        let mut header=end as u8;
        if deadline!=0 { data[end..end+8].copy_from_slice(&deadline.to_le_bytes()); header|=128; }
        Some(Self::Inline {split:key.len() as u8,end:header,data})
    }
    fn new(key:&[u8],row:Row)->Self {
        Self::inline(key,row.value.bytes(),row.deadline)
            .unwrap_or_else(||Self::External(Arc::new((Value::from_slice(key),row))))
    }
    fn key(&self)->&[u8] {
        match self {Self::Inline{split,data,..}=>&data[..*split as usize],Self::External(pair)=>pair.0.bytes()}
    }
    fn view(&self)->Entry<'_> {
        match self {
            Self::Inline {split,end,data}=>{
                let n=(end&127) as usize;
                let deadline=if end&128==0 {0} else {u64::from_le_bytes(data[n..n+8].try_into().unwrap())};
                Entry {value:&data[*split as usize..n],deadline}
            }
            Self::External(pair)=>pair.1.view(),
        }
    }
    fn replace(&mut self,row:Row)->Option<Row> {
        if let Some(compact)=Self::inline(self.key(),row.value.bytes(),row.deadline) {
            let old=std::mem::replace(self,compact);
            return match old {Self::Inline{..}=>None,Self::External(pair)=>Arc::try_unwrap(pair).ok().map(|p|p.1)};
        }
        match self {
            Self::External(pair)=>Some(std::mem::replace(&mut Arc::make_mut(pair).1,row)),
            Self::Inline{..}=>{*self=Self::External(Arc::new((Value::from_slice(self.key()),row)));None}
        }
    }
    fn retire(self)->Row {
        match self {
            Self::External(pair)=>Arc::unwrap_or_clone(pair).1,
            inline=>{let v=inline.view();Row {value:Value::from_slice(v.value),deadline:v.deadline}}
        }
    }
    fn set_deadline(&mut self,d:u64) {
        if let Some(inline)=Self::inline(self.key(),self.view().value,d) {*self=inline;return;}
        match self {
            Self::External(pair)=>Arc::make_mut(pair).1.deadline=d,
            Self::Inline{..}=>{
                let row=Row {value:Value::from_slice(self.view().value),deadline:d};
                *self=Self::new(self.key(),row);
            }
        }
    }
    fn patch(&mut self,offset:usize,v:&[u8])->bool {
        match self {
            Self::External(pair)=>Arc::make_mut(pair).1.value.patch(offset,v),
            Self::Inline {data,split,end}=>{
                let n=(*end&127) as usize-*split as usize;
                if offset>n || v.len()>n-offset {return false;}
                let at=*split as usize+offset;
                data[at..at+v.len()].copy_from_slice(v);
                true
            }
        }
    }
}
#[derive(Clone)]
struct Slot {hash:u64,record:Record}
#[derive(Clone,Default)]
pub(crate) struct Page {table:HashTable<Slot>, first:u64}
impl Page {
    fn changed(&mut self,old:u64,new:u64) {
        if old!=0 && old==self.first && (new==0 || new>old) {
            self.first=self.table.iter().map(|s|s.record.view().deadline).filter(|&v|v!=0).min().unwrap_or(0);
        } else if new!=0 && (self.first==0 || new<self.first) {self.first=new;}
    }
    fn trim(&mut self) {
        if self.table.capacity()>=64 && self.table.len()<self.table.capacity()/4 {
            self.table.shrink_to_fit(|s|s.hash);
        }
    }
    fn put(&mut self,k:&[u8],h:u64,row:Row)->Option<Row> {
        let new=row.deadline;
        let (old,retired)=match self.table.entry(h,|s|s.record.key()==k,|s|s.hash) {
            Bucket::Occupied(mut e)=>{
                let r=&mut e.get_mut().record;
                let old=r.view().deadline;
                (old,r.replace(row))
            }
            Bucket::Vacant(e)=>{e.insert(Slot {hash:h,record:Record::new(k,row)});(0,None)}
        };
        self.changed(old,new);
        retired
    }
}
#[derive(Clone)]
pub(crate) enum Index {Small(Option<Arc<Page>>),Large(Arc<Directory>)}
impl Default for Index {fn default()->Self {Self::Small(None)}}
fn page_id(h:u64)->usize {((h>>20) as usize)&(COUNT-1)}

impl Index {
    fn pages(&self)->&[Option<Arc<Page>>] {
        match self {Self::Small(p)=>std::slice::from_ref(p),Self::Large(d)=>&**d}
    }
    fn page(&self,h:u64)->&Option<Arc<Page>> {
        match self {Self::Small(p)=>p,Self::Large(d)=>&d[page_id(h)]}
    }
    fn slot(&mut self,h:u64)->&mut Option<Arc<Page>> {
        match self {Self::Small(p)=>p,Self::Large(d)=>&mut Arc::make_mut(d)[page_id(h)]}
    }
    pub(crate) fn peek(&self,k:&[u8],h:u64)->Option<Entry<'_>> {
        self.page(h).as_ref()?.table.find(h,|s|s.record.key()==k).map(|s|s.record.view())
    }
    pub(crate) fn put(&mut self,k:&[u8],h:u64,row:Row)->Option<Row> {
        let p=Arc::make_mut(self.slot(h).get_or_insert_with(Arc::default));
        let retired=p.put(k,h,row);
        if p.table.len()==SPLIT+1 && matches!(self,Self::Small(_)) {
            let Self::Small(Some(root))=std::mem::take(self) else {unreachable!()};
            let mut pages=Directory::default();
            for slot in Arc::unwrap_or_clone(root).table {
                let page=Arc::make_mut(pages[page_id(slot.hash)].get_or_insert_with(Arc::default));
                let d=slot.record.view().deadline;
                page.table.insert_unique(slot.hash,slot,|s|s.hash);
                page.changed(0,d);
            }
            *self=Self::Large(Arc::new(pages));
        }
        retired
    }
    pub(crate) fn remove(&mut self,k:&[u8],h:u64)->Option<Row> {
        // A miss during a pinned cut must not copy a directory or hash page.
        let page=self.page(h).as_ref()?;
        if (Arc::strong_count(page)>1 || matches!(self,Self::Large(d) if Arc::strong_count(d)>1)) && self.peek(k,h).is_none() {
            return None;
        }
        let slot=self.slot(h);
        let page=Arc::make_mut(slot.as_mut().unwrap());
        let (s,_)=page.table.find_entry(h,|s|s.record.key()==k).ok()?.remove();
        let old=s.record.retire();
        if page.table.is_empty() {
            *slot=None;
            if self.pages().iter().all(Option::is_none) {*self=Self::default();}
        } else {
            page.changed(old.deadline,0);
            page.trim();
        }
        Some(old)
    }
    pub(crate) fn patch(&mut self,k:&[u8],h:u64,offset:usize,bytes:&[u8])->bool {
        let Some(root)=self.slot(h) else {return false;};
        Arc::make_mut(root).table.find_mut(h,|s|s.record.key()==k).is_some_and(|s|s.record.patch(offset,bytes))
    }
    pub(crate) fn set_deadline(&mut self,k:&[u8],h:u64,at:u64)->bool {
        let Some(root)=self.slot(h) else {return false;};
        let page=Arc::make_mut(root);
        let Some(s)=page.table.find_mut(h,|s|s.record.key()==k) else {return false;};
        let old=s.record.view().deadline;
        s.record.set_deadline(at);
        page.changed(old,at);
        true
    }
    pub(crate) fn scan(&self,mut f:impl FnMut(&[u8],Entry<'_>)) {
        for p in self.pages().iter().flatten() {
            for slot in &p.table {f(slot.record.key(),slot.record.view());}
        }
    }
    pub(crate) fn expire(&mut self,now:u64,limit:usize)->usize {
        let due=|p:&Option<Arc<Page>>|p.as_ref().is_some_and(|p|p.first!=0 && p.first<=now);
        if limit==0 || !self.pages().iter().any(due) {return 0;}
        let pages:&mut [_]=match self {Self::Small(p)=>std::slice::from_mut(p),Self::Large(d)=>&mut Arc::make_mut(d)[..]};
        let mut n=0;
        for slot in pages {
            if !due(slot) {continue;}
            let p=Arc::make_mut(slot.as_mut().unwrap());
            p.table.retain(|s|{
                let at=s.record.view().deadline;
                if n<limit && at!=0 && at<=now {n+=1;false} else {true}
            });
            if p.table.is_empty() {*slot=None;} else {p.changed(p.first,0);p.trim();}
            if n==limit {break;}
        }
        if self.pages().iter().all(Option::is_none) {*self=Self::default();}
        n
    }
}
