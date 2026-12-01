#!/usr/bin/env python3
"""Generate bounded test drivers for real public fixed-N transaction instances."""
import sys
from pathlib import Path

max_n=int(sys.argv[1])
assert max_n in (1,31,63)
HEAD=r'''
use nazo_state::{Change, DurableStore, EntryRef, Store};
use std::path::Path;

type Bytes=Vec<u8>;
type Memory=Store<Bytes,Bytes>;
type Sync=DurableStore<Bytes,Bytes>;

#[derive(Clone,Copy)]
enum Op { Put, Del }

trait Transaction {
    fn transact<const N:usize>(
        &self, k:[Bytes;N],
        f:impl FnOnce([Option<EntryRef<'_,Bytes>>;N])->([Change<Bytes>;N],usize)
    )->usize;
}
impl Transaction for Memory {
    fn transact<const N:usize>(
        &self, k:[Bytes;N],
        f:impl FnOnce([Option<EntryRef<'_,Bytes>>;N])->([Change<Bytes>;N],usize)
    )->usize { Memory::transaction(self,k,f).unwrap() }
}
impl Transaction for Sync {
    fn transact<const N:usize>(
        &self, k:[Bytes;N],
        f:impl FnOnce([Option<EntryRef<'_,Bytes>>;N])->([Change<Bytes>;N],usize)
    )->usize { Sync::transaction(self,k,f).unwrap() }
}
// Each reachable exact arity includes the real STORE and durable code,
// with the operation determined at runtime. No syntactic noop arms.
#[inline(never)]
fn fixed<E:Transaction,const N:usize>(db:&E,op:Op,keys:Vec<Bytes>, values:Vec<Bytes>)->usize {
    let keys:[Bytes;N]=keys.try_into().unwrap();
    let mut values=values.into_iter();
    db.transact(keys, move |before| match op {
        Op::Put => (std::array::from_fn(|_| Change::set(values.next().unwrap())),N),
        Op::Del => {
            let count=before.iter().filter(|v| v.is_some()).count();
            let changes=std::array::from_fn(|_| Change::Delete);
            (changes,count)
        }
    })
}
fn dispatch<E:Transaction>(db:&E,op:Op,keys:Vec<Bytes>,values:Vec<Bytes>)->usize {
    match keys.len() {
'''
TAIL=r'''
        _ => panic!("out of build arity"),
    }
}
fn main(){
    let arg: Vec<_> = std::env::args_os().collect();
    let n:usize=arg[2].to_str().unwrap().parse().unwrap();
    let op=match arg[3].to_str().unwrap() {"put" => Op::Put, "del" => Op::Del, _=>unreachable!()};
    match op {Op::Put=>assert!(n<=31), Op::Del=>assert!(n<=63)};
    let keys=(0..n).map(|i| (i as u64).to_le_bytes().to_vec()).collect();
    let values=(0..n).map(|i| vec![i as u8]).collect();
    let expected=match op { Op::Put=>n, Op::Del=>0 };
    let result=match arg[1].to_str().unwrap(){
        "memory"=>dispatch(&Memory::new(),op,keys,values),
        "sync"=>dispatch(&Sync::open(Path::new(&arg[4])).unwrap(),op,keys,values),
        _=>unreachable!()
    };
    assert_eq!(result,expected);
    println!("{result}");
}
'''
arms=''.join(f'        {n} => fixed::<E,{n}>(db,op,keys,values),\n' for n in range(1,max_n+1))
Path(sys.argv[2]).write_text(HEAD+arms+TAIL)

