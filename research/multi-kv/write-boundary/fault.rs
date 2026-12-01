use nazo_state::{Change, DurableStore};
use std::{ffi::c_void, io, path::Path, thread};

type Db = DurableStore<Vec<u8>, Vec<u8>>;

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const std::ffi::c_char) -> *mut c_void;
}

fn fault_marker() -> unsafe extern "C" fn(i32) {
    let p = unsafe { dlsym(std::ptr::null_mut(), c"write_boundary_mark".as_ptr()) };
    assert!(!p.is_null(), "load the controlled ENOSPC witness");
    unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn(i32)>(p) }
}

fn keys() -> [Vec<u8>; 2] { [b"a".to_vec(), b"b".to_vec()] }

fn set(db: &Db, key: Vec<u8>, value: &[u8]) -> io::Result<()> {
    db.insert(key, value.to_vec()).map(drop)
}

fn single(db: &Db, op: &str, i: usize) -> io::Result<()> {
    if op == "mset" {
        set(db, keys()[i].clone(), [b"new-a", b"new-b"][i])
    } else {
        assert!(op == "del");
        assert!(db.remove(keys()[i].clone())?.is_some());
        Ok(())
    }
}

fn transaction(db: &Db, op: &str) -> io::Result<()> {
    db.transaction(keys(), |prior| {
        assert!(prior.iter().all(Option::is_some));
        match op {
            "mset" => ([Change::set(b"new-a".to_vec()), Change::set(b"new-b".to_vec())], ()),
            "del" => ([Change::Delete, Change::Delete], ()),
            _ => unreachable!(),
        }
    })
}

fn main() -> io::Result<()> {
    let a: Vec<_> = std::env::args().collect();
    let db = Db::open(Path::new(&a[2]))?;
    match a[1].as_str() {
        "seed" => {
            set(&db, b"a".to_vec(), b"old-a")?;
            set(&db, b"b".to_vec(), b"old-b")?;
        }
        "read" => {
            for key in keys() {
                let val = db.read(key.as_slice(), |v| v.cloned())?;
                println!("{}", val.map_or_else(|| "-".into(), |v| String::from_utf8(v).unwrap()));
            }
        }
        "duplicates" => {
            let failure: io::Result<()> = db.transaction([b"a".to_vec(), b"a".to_vec()], |_| {
                panic!("a duplicate key callback must not run")
            });
            assert_eq!(failure.unwrap_err().kind(), io::ErrorKind::InvalidInput);
            let store = nazo_state::Store::<Vec<u8>, Vec<u8>>::new();
            let failure: Result<(), nazo_state::DuplicateKey> = store.transaction([b"a".to_vec(), b"a".to_vec()], |_| {
                panic!("a duplicate key callback must not run")
            });
            assert!(failure.is_err());
            println!("duplicate=false-admission");
        }
        "expired-keep" | "expired-delete" => {
            let keep = a[1] == "expired-keep";
            let key = b"a".to_vec();
            let memory = nazo_state::Store::<Vec<u8>, Vec<u8>>::new();
            let expiry = std::time::Instant::now() + std::time::Duration::from_millis(250);
            db.insert_until(key.clone(), b"old-a".to_vec(), expiry)?;
            memory.insert_until(key.clone(), b"old-a".to_vec(), expiry);
            assert!(db.read(key.as_slice(), |v| v.is_some())?);
            while std::time::Instant::now() < expiry {
                thread::sleep(std::time::Duration::from_millis(1));
            }
            assert_eq!(db.resident_len()?, 1);
            assert_eq!(memory.resident_len(), 1);
            let change = || if keep { Change::Keep } else { Change::Delete };
            let sync_count = db.transaction([key.clone()], |[prior]| ([change()], usize::from(prior.is_some())))?;
            let memory_count = memory.transaction([key], |[prior]| ([change()], usize::from(prior.is_some()))).unwrap();
            assert_eq!((sync_count,memory_count), (0,0));
            assert_eq!(db.resident_len()?, usize::from(keep));
            assert_eq!(memory.resident_len(), usize::from(keep));
            println!("{}", db.resident_len()?);
        }

        "cut" => {
            single(&db, &a[3], 0)?;
            println!("BETWEEN_KEYS");
            io::Write::flush(&mut io::stdout())?;
            loop { thread::park(); }
        }
        mode => {
            let mark = fault_marker();
            match mode {
                "loop-fault" => {
                    unsafe { mark(3) };
                    single(&db, &a[3], 0)?;
                    let failure = single(&db, &a[3], 1).unwrap_err();
                    unsafe { mark(0) };
                    assert_eq!(failure.raw_os_error(), Some(28));
                    assert!(db.read(b"a".as_slice(), |_| ()).is_err());
                    println!("ERR 28");
                }
                "atomic-fault" => {
                    unsafe { mark(2) };
                    let failure = transaction(&db, &a[3]).unwrap_err();
                    unsafe { mark(0) };
                    assert_eq!(failure.raw_os_error(), Some(28));
                    assert!(db.read(b"a".as_slice(), |_| ()).is_err());
                    println!("ERR 28");
                }
                "atomic-beyond" | "loop-beyond" => {
                    let cut = if mode == "atomic-beyond" { 3 } else { 5 };
                    unsafe { mark(cut) };
                    if mode == "atomic-beyond" {
                        transaction(&db, &a[3])?;
                    } else {
                        single(&db, &a[3], 0)?;
                        single(&db, &a[3], 1)?;
                    }
                    unsafe { mark(0) };
                    println!("OK");
                }
                _ => unreachable!(),
            }
        }
    }
    Ok(())
}

