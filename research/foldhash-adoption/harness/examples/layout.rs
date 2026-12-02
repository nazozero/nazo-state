use std::{collections::hash_map::RandomState,mem::size_of};
use nazo_state::Store;
fn main(){println!("std builder={} store={}, fold builder={} store={}",size_of::<RandomState>(),size_of::<Store<u64,u64>>(),size_of::<foldhash::fast::RandomState>(),size_of::<Store<u64,u64,foldhash::fast::RandomState>>());}
