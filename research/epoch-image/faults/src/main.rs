use nazo_epoch_image::ImageStore;
use std::env;
use std::path::Path;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let [mode, directory] = args.as_slice() else {
        panic!("expected seed/update/check plus a private test directory");
    };
    let path = Path::new(directory);
    let store = ImageStore::open(path, 2).unwrap();
    let visible_len = || {
        store.read(b"key", |entry| {
            let bytes = entry.unwrap();
            match bytes.len() {
                64 => assert!(bytes.iter().all(|byte| *byte == 1)),
                8192 => assert!(bytes.iter().all(|byte| *byte == 2)),
                n => panic!("partial value: {n} bytes"),
            }
            bytes.len()
        })
    };

    match mode.as_str() {
        "seed" => {
            store.insert(b"key".to_vec(), vec![1; 64]);
            store.save().unwrap();
        }
        "check" => println!("visible_bytes={}", visible_len()),
        "update" => {
            assert_eq!(visible_len(), 64);
            store.insert(b"key".to_vec(), vec![2; 8192]);
            match store.save() {
                Ok(()) => println!("save=ok"),
                Err(e) => {
                    assert_eq!(visible_len(), 8192);
                    assert!(store.save().is_err());
                    assert!(ImageStore::open(path, 2).is_err());
                    println!(
                        "save=error errno={:?} retry_blocked=true exclusive_held=true",
                        e.raw_os_error()
                    );
                }
            }
        }
        _ => panic!("unknown operation"),
    }
}
