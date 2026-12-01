use nazo_local_durability::{Change, DurableStore, Layout};
use std::{env, io, path::Path};

fn main() {
    let a: Vec<_> = env::args().collect();
    let open = || DurableStore::<String,Vec<u8>>::open_layout(Path::new(&a[2]), 32,
        Layout {lanes:1, bytes_per_lane:128*1024, witnesses_per_lane:256, preinitialize:true});
    let s = match open() {
        Ok(s) => s,
        Err(e) => {
            println!("open_error {:?} {e}", e.kind());
            return;
        }
    };
    if a[1] == "read" {
        let x = s.read("x",|v|v.map(|v|v[0])).unwrap();
        let y = s.read("y",|v|v.map(|v|v[0])).unwrap();
        assert_eq!(x, y);
        assert!(x==Some(1)||x==Some(2), "{x:?}");
        assert_eq!(s.read("cold", |v|v.map(|v|v[0])).unwrap(),Some(7));
        assert!(s.read("tombstone", |v|v.is_none()).unwrap());
        println!("recovered {}", x.unwrap());
        if a.get(3).is_some_and(|arg| arg=="reclaim") {
            s.checkpoint().unwrap();
            assert_eq!(s.counters().checkpoints,1);
        }
        return;
    }
    let pair = |v| s.transaction(["x".to_string(),"y".to_string()], |_| {
        ([Change::set(vec![v;4096]), Change::set(vec![v;4096])],())
    });
    s.insert("cold".into(),vec![7]).unwrap();
    s.insert("tombstone".into(),vec![8]).unwrap();
    s.remove("tombstone".into()).unwrap();
    pair(1).unwrap();
    // Dynamically arm the test shim only after setup and the oracle's first ACK.
    println!("ack 1");
    let symbol = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"nazo74_prepare_fault".as_ptr()) };
    assert!(!symbol.is_null(), "missing fault shim");
    let arm: unsafe extern "C" fn(libc::c_int) = unsafe { std::mem::transmute(symbol) };
    let m: i32 = a[3].parse().unwrap();
    unsafe { arm(m); }
    let result: io::Result<()> = if m>=20 {s.checkpoint()} else {pair(2)};
    match result {
        Ok(()) => println!("ack 2"),
        Err(e) => {
            assert_eq!(e.raw_os_error(),Some(libc::EIO),"{e}");
            assert!(s.read("x",|v|v.is_some()).is_err());
            println!("eio poisoned");
        }
    }
}
