use nazo_state::DurableStore;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::{fs, io, path::{Path, PathBuf}, thread, time::Duration};

type Store = DurableStore<u32,u32>;

fn lengths(path:&Path)->[u64;4] {
    std::array::from_fn(|i|fs::metadata(path.join(format!("lane-{i}/state.wal"))).unwrap().len())
}

fn grown(before:[u64;4], after:[u64;4])->usize {
    let mut changed=(0..4).filter(|&i|after[i]>before[i]);
    let lane=changed.next().unwrap();
    assert!(changed.next().is_none(), "more than one WAL grew");
    lane
}

fn wait(rx:&Receiver<()>) {
    rx.recv_timeout(Duration::from_secs(15)).unwrap();
}

fn check(store:&Store, expected:u32) {
    for (k,v) in [(17,expected), (300,900), (301,901)] {
        assert_eq!(store.read(&k, |v|v.copied()).unwrap(),Some(v));
    }
}

fn main()->io::Result<()> {
    let mut args=std::env::args_os().skip(1);
    let path=PathBuf::from(args.next().unwrap());
    let mode=args.next().unwrap();
    let store=Store::open_partitioned_with_shards(&path,256)?;
    if mode=="checkpoint" {
        check(&store,99);
        store.checkpoint()?;
        store.insert(17,100)?;
        println!("key mode recovered worker history and checkpointed");
        return Ok(());
    }
    if mode=="read" {
        check(&store,100);
        println!("worker mode recovered key-mode checkpoint and suffix");
        return Ok(());
    }
    assert_eq!(mode,"write");
    let lanes=thread::scope(|s| {
        let mut workers:Vec<(Sender<(u32,u32)>,Receiver<()>)>=Vec::new();
        for _ in 0..8 {
            let (tx,rx)=channel();
            let (done_tx,done_rx)=channel();
            let store=&store;
            s.spawn(move || {
                for (k,v) in rx {
                    store.insert(k,v).unwrap();
                    done_tx.send(()).unwrap();
                }
            });
            workers.push((tx,done_rx));
        }
        let mut lanes=Vec::new();
        for (i,(tx,done)) in workers.iter().enumerate() {
            let before=lengths(&path);
            tx.send((17,i as u32+1)).unwrap();
            wait(done);
            lanes.push(grown(before,lengths(&path)));
        }
        assert_eq!(lanes,[0,1,2,3,0,1,2,3]);
        // Two non-conflicting requests share one file when only workers 0
        // and 4 remain active. The six unused threads retain their bindings.
        let before=lengths(&path);
        workers[0].0.send((300,900)).unwrap();
        workers[4].0.send((301,901)).unwrap();
        wait(&workers[0].1);
        wait(&workers[4].1);
        let sparse=grown(before,lengths(&path));
        assert_eq!(sparse,lanes[0]);
        // Later writes return to worker 0 after all eight callers have
        // affected the same key. WAL file order is the wrong replay order.
        let before=lengths(&path);
        workers[0].0.send((17,99)).unwrap();
        wait(&workers[0].1);
        assert_eq!(grown(before,lengths(&path)),lanes[0]);
        lanes
    });
    check(&store,99);
    println!("same_key_ack_lanes={lanes:?} reused_worker_lane=0 sparse_0_4_lane=0 live_final=99");
    Ok(())
}

