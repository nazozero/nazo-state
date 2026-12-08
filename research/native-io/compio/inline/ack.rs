use nazo_state::PersistentStore;
use std::{io::{self,Write},path::Path};
fn run<const SYNC:bool>(action:&str,p:&Path)->io::Result<()>{
    // Empty ordinary WAL chooses the identical per-ACK contract on Linux as well.
    if !p.join("state.wal").exists(){drop(PersistentStore::<false>::open(p)?);}
    let store=PersistentStore::<SYNC>::open(p)?;
    if action=="write" {
        for i in 0..32u64 {
            store.insert(i.to_le_bytes().to_vec(),vec![i as u8;1024])?;
            println!("ACK {i}");
            io::stdout().flush()?;
            let mut permit=String::new();
            if io::stdin().read_line(&mut permit)?==0{return Ok(());}
        }
    } else {
        for i in 0..32u64 {
            store.read(&i.to_le_bytes(),|v|assert_eq!(v.unwrap(),&[i as u8;1024]))?;
        }
        store.checkpoint()?;
        store.insert(b"following".to_vec(),vec![91u8;1024])?;
        drop(store);
        let reopened=PersistentStore::<SYNC>::open(p)?;
        reopened.read(b"following",|v|assert_eq!(v.unwrap(),&[91u8;1024]))?;
        for i in 0..32u64 {reopened.read(&i.to_le_bytes(),|v|assert_eq!(v.unwrap(),&[i as u8;1024]))?;}
    }
    Ok(())
}
fn main()->io::Result<()> {
    let args:Vec<_>=std::env::args().skip(1).collect();
    if args[0]=="sync"{run::<true>(&args[1],Path::new(&args[2]))}else{run::<false>(&args[1],Path::new(&args[2]))}
}
