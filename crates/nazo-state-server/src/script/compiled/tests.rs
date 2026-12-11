use super::*;
use crate::script::{self, Cache, Scripts};

fn seed(cache: &Scripts, n: usize, bytes: usize) {
    let key = format!("{n:040x}");
    cache.remember(&key, b"return 7", true);
    // Opaque payloads exercise only retained-allocation ownership. These
    // synthetic bytes are never loaded or executed by a Lua VM.
    cache.remember_image(&key, b"return 7", vec![7; bytes]);
}

fn flush(cache: &Scripts) {
    let bytes = b"SCRIPTFLUSHSYNC";
    let spans = [(0, 6), (6, 11), (11, 15)];
    let mut out = Vec::new();
    script::script_command(
        cache,
        crate::resp::Args::from_spans(bytes, &spans),
        &mut out,
    );
    assert_eq!(out, b"+OK\r\n");
}

#[test]
fn retained_image_limits_include_leases_across_flush_and_final_drop() {
    let cache = Scripts::default();
    assert!(cache.compiled_retention.get().is_none());
    assert!(cache.cache.lock().unwrap().images.is_none());
    for n in 0..MAX_RETAINED_BYTES / MAX_IMAGE_BYTES {
        seed(&cache, n, MAX_IMAGE_BYTES);
    }
    let owner = cache.compiled_retention.get().unwrap().clone();
    assert_eq!(owner.bytes.load(Ordering::Relaxed), MAX_RETAINED_BYTES);
    let mut held: Vec<_> = cache
        .cache
        .lock()
        .unwrap()
        .images
        .as_ref()
        .unwrap()
        .values()
        .cloned()
        .collect();
    flush(&cache);
    assert!(cache.cache.lock().unwrap().images.is_none());
    assert_eq!(owner.bytes.load(Ordering::Relaxed), MAX_RETAINED_BYTES);
    seed(&cache, 1000, 1);
    assert!(cache.cache.lock().unwrap().images.is_none());
    let released = held.pop().unwrap();
    let gone = Arc::downgrade(&released);
    drop(released);
    assert!(gone.upgrade().is_none());
    assert_eq!(
        owner.bytes.load(Ordering::Relaxed),
        MAX_RETAINED_BYTES - MAX_IMAGE_BYTES
    );
    seed(&cache, 1000, MAX_IMAGE_BYTES);
    assert_eq!(owner.bytes.load(Ordering::Relaxed), MAX_RETAINED_BYTES);
    drop(held);
    assert_eq!(owner.bytes.load(Ordering::Relaxed), MAX_IMAGE_BYTES);
    flush(&cache);
    assert_eq!(owner.bytes.load(Ordering::Relaxed), 0);
    assert_eq!(owner.images.load(Ordering::Relaxed), 0);
    assert!(Arc::ptr_eq(&owner, cache.compiled_retention.get().unwrap()));
    seed(&cache, 2000, MAX_IMAGE_BYTES + 1);
    assert!(cache.cache.lock().unwrap().images.is_none());
    for n in 0..MAX_IMAGES + 1 {
        seed(&cache, n, 1);
    }
    assert_eq!(owner.images.load(Ordering::Relaxed), MAX_IMAGES);
    assert_eq!(owner.bytes.load(Ordering::Relaxed), MAX_IMAGES);
    // Cache destruction and final-held-image destruction share the same
    // accounting path as FLUSH; no permanent service/VM owner survives.
    *cache.cache.lock().unwrap() = Cache::default();
    assert_eq!(owner.images.load(Ordering::Relaxed), 0);
    assert_eq!(owner.bytes.load(Ordering::Relaxed), 0);
    let gone = Arc::downgrade(&owner);
    drop(cache);
    drop(owner);
    assert!(gone.upgrade().is_none());
}

#[test]
fn concurrent_same_source_publication_retains_only_one_image() {
    let cache = Scripts::default();
    let source = b"return 7";
    let hash = script::digest(source);
    cache.remember(&hash, source, true);
    std::thread::scope(|scope| {
        let mut starts = Vec::new();
        for _ in 0..8 {
            let cache = &cache;
            let hash = &hash;
            let (start, ready) = std::sync::mpsc::channel();
            starts.push(start);
            scope.spawn(move || {
                let bytes = vec![7; MAX_IMAGE_BYTES];
                if ready.recv().is_ok() {
                    cache.remember_image(hash, source, bytes);
                }
            });
        }
        // A failed later spawn unwinds these senders before scope joins,
        // so no already-started participant is stranded at a barrier.
        for start in starts {
            start.send(()).unwrap();
        }
    });
    let owner = cache.compiled_retention.get().unwrap().clone();
    assert_eq!(
        cache.cache.lock().unwrap().images.as_ref().unwrap().len(),
        1
    );
    assert_eq!(owner.images.load(Ordering::Relaxed), 1);
    assert_eq!(owner.bytes.load(Ordering::Relaxed), MAX_IMAGE_BYTES);
    flush(&cache);
    assert_eq!(owner.images.load(Ordering::Relaxed), 0);
    assert_eq!(owner.bytes.load(Ordering::Relaxed), 0);
}
