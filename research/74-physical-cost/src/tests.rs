use super::*;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

static TEMP_ID: AtomicUsize = AtomicUsize::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let n = TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("nazo-shadow-{}-{n}", std::process::id()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn config(cap: usize) -> Config {
    Config { slots: cap, max_encoded_value: 4192, shards: 16 }
}

fn state(store: &ShadowStore<Vec<u8>>, k: u64) -> Option<Vec<u8>> {
    store.read(&k, |v| v.cloned()).unwrap()
}

#[test]
fn native_borrow_ownership_and_bounds() {
    let tmp = Temp::new();
    let path = tmp.file("native");
    let s = ShadowStore::open(&path, config(8)).unwrap();
    let bytes = vec![6u8; 4000];
    let ptr = bytes.as_ptr();
    s.insert(3, bytes).unwrap();
    assert_eq!(s.read(&3, |v| v.unwrap().as_ptr()).unwrap(), ptr);
    assert_eq!(s.prepare_read(&3).unwrap().read(|v| v.unwrap().as_ptr()).unwrap(), ptr);
    assert!(ShadowStore::<Vec<u8>>::open(&path, config(8)).is_err());
    assert!(s.insert(8, vec![9]).is_err());
    assert!(s.insert(3, vec![0; 6000]).is_err());
    assert!(s.transaction([3, 3], |_| -> ([Change<Vec<u8>>;2], ()) {panic!("duplicate was admitted")}).is_err());
    assert!(!s.insert_if_absent(3, vec![9], None).unwrap());
    let owned = s.remove(3).unwrap().unwrap();
    assert_eq!(owned.as_ptr(), ptr);
    assert_eq!(s.resident_len().unwrap(), 0);
    assert!(s.remove(3).unwrap().is_none());
    s.checkpoint().unwrap();
    s.shrink_to_fit().unwrap();
    drop(s);
    assert_eq!(state(&ShadowStore::open(path, config(8)).unwrap(), 3), None);
}

#[test]
fn ttl_reopens_and_never_revives_old_state() {
    let tmp = Temp::new();
    let p = tmp.file("ttl");
    let cfg = config(8);
    let s = ShadowStore::<Vec<u8>>::open(&p, cfg).unwrap();
    s.insert(0, vec![1]).unwrap();
    s.set_expiration(&0, Some(Instant::now() + Duration::from_secs(15))).unwrap();
    s.insert_until(1, vec![2], Instant::now() - Duration::from_millis(1)).unwrap();
    s.insert_until(2, vec![3], Instant::now() + Duration::from_millis(40)).unwrap();
    drop(s);
    std::thread::sleep(Duration::from_millis(70));
    let s = ShadowStore::<Vec<u8>>::open(&p, cfg).unwrap();
    assert_eq!(state(&s, 0), Some(vec![1]));
    assert_eq!(state(&s, 1), None);
    assert_eq!(state(&s, 2), None);
    assert!(!s.set_expiration(&2, None).unwrap());
    assert!(s.insert_if_absent(2, vec![10], None).unwrap());
    s.set_expiration(&0, None).unwrap();
    drop(s);
    let s = ShadowStore::open(p, cfg).unwrap();
    assert_eq!(state(&s, 2), Some(vec![10]));
}

fn write_pair(s: &ShadowStore<Vec<u8>>, v: u8, n: usize) {
    s.transaction([0, 1], |_| ([Change::set(vec![v; n]), Change::set(vec![v+1; n])], ())).unwrap();
}

#[test]
fn sector_reorder_and_torn_anchor_model() {
    let tmp = Temp::new();
    let p = tmp.file("original");
    let cfg = config(4);
    let s = ShadowStore::<Vec<u8>>::open(&p, cfg).unwrap();
    write_pair(&s, 14, 96);
    let old = fs::read(&p).unwrap();
    write_pair(&s, 24, 96);
    drop(s);
    let new = fs::read(&p).unwrap();
    assert!(old.len() == new.len());
    let sectors: Vec<_> = old.chunks(512).zip(new.chunks(512)).enumerate()
        .filter_map(|(i,(a,b))| (a != b).then_some(i)).collect();
    assert!((4..=12).contains(&sectors.len()));
    let sample = tmp.file("model");
    let mut published = 0;
    for mask in 0..(1 << sectors.len()) {
        let mut image = old.clone();
        for (j, i) in sectors.iter().enumerate() {
            if mask & (1 << j) == 0 { continue; }
            let start = i * 512;
            image[start..start+512].copy_from_slice(&new[start..start+512]);
        }
        fs::write(&sample, image).unwrap();
        let s = ShadowStore::open(&sample, cfg).unwrap();
        let actual = (state(&s,0).unwrap(),state(&s,1).unwrap());
        let is_new = mask == (1 << sectors.len()) - 1;
        let expected = if is_new {published+=1; (24,25)} else {(14,15)};
        assert_eq!(actual, (vec![expected.0;96],vec![expected.1;96]), "mask {mask:#x}");
    }
    assert_eq!(published,1);
}

#[test]
fn crash_recovery_protects_previous_version_before_third_slot_reuse() {
    let tmp = Temp::new();
    let p = tmp.file("rotate");
    let cfg = config(4);
    let s = ShadowStore::<Vec<u8>>::open(&p, cfg).unwrap();
    for v in 1..20 { write_pair(&s, v, 4096); }
    let d = s.disk.lock().unwrap();
    let active = d.active;
    let variant = d.roots[active].as_ref().unwrap().selectors[0];
    assert_eq!(fs::metadata(&p).unwrap().len(), cfg.len());
    drop(d);
    drop(s);
    let file = OpenOptions::new().write(true).open(&p).unwrap();
    file.write_all_at(&[0xC4; 128], cfg.offset(0, variant) + 128).unwrap();
    file.sync_data().unwrap();
    drop(file);
    let s = ShadowStore::<Vec<u8>>::open(&p, cfg).unwrap();
    assert_eq!(state(&s, 0), Some(vec![18;4096]));
    assert_eq!(state(&s, 1), Some(vec![19;4096]));
    write_pair(&s, 40, 4096);
    drop(s);
    let s = ShadowStore::open(p, cfg).unwrap();
    assert_eq!(state(&s,0), Some(vec![40;4096]));
    assert_eq!(state(&s,1), Some(vec![41;4096]));
}

#[test]
fn no_readers_observe_partial_transaction() {
    let tmp = Temp::new();
    let p = tmp.file("parallel");
    let s = Arc::new(ShadowStore::open(&p, config(128)).unwrap());
    write_pair(&s, 5, 128);
    let writer = s.clone();
    let reader = s.clone();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            for i in 1..70 { write_pair(&writer, i, 128); }
        });
        scope.spawn(move || {
            for _ in 0..300 {
                reader.transaction([0,1], |values| {
                    let a = values[0].unwrap().value[0];
                    let b = values[1].unwrap().value[0];
                    assert_eq!(b, a+1);
                    ([Change::Keep,Change::Keep], ())
                }).unwrap();
            }
        });
    });
}

#[test]
fn failed_io_closes_reads_and_preserves_synced_state() {
    let t = Temp::new();
    let p = t.file("fault");
    let cfg = config(8);
    let s = ShadowStore::<Vec<u8>>::open(&p, cfg).unwrap();
    write_pair(&s, 1, 96);
    let prep = s.prepare_read(&0).unwrap();
    let r = File::open(&p).unwrap();
    s.disk.lock().unwrap().file = r;
    assert!(s.insert(0, vec![0x28;96]).is_err());
    assert!(prep.read(|_| panic!("post-error callback ran")).is_err());
    assert!(s.read(&1, |_| panic!("post-error read ran")).is_err());
    assert!(s.insert(2, vec![1]).is_err());
    drop(s);
    let s = ShadowStore::open(p,cfg).unwrap();
    assert_eq!(state(&s,0), Some(vec![1;96]));
    assert_eq!(state(&s,1), Some(vec![2;96]));
}

#[test]
fn keeps_cold_member_after_hot_member_exhausts_three_slots() {
    let tmp = Temp::new();
    let p = tmp.file("cold-member");
    let cfg = config(4);
    let s = ShadowStore::<Vec<u8>>::open(&p, cfg).unwrap();
    write_pair(&s, 71, 128);
    for x in 101u8..113 {
        s.insert(0, vec![x; 128]).unwrap();
    }
    drop(s);
    let s = ShadowStore::<Vec<u8>>::open(&p, cfg).unwrap();
    assert_eq!(state(&s, 0), Some(vec![112; 128]));
    assert_eq!(state(&s, 1), Some(vec![72; 128]));
    s.remove(0).unwrap();
    drop(s);
    let recovered = ShadowStore::<Vec<u8>>::open(&p, cfg).unwrap();
    assert_eq!(state(&recovered, 0), None);
    assert_eq!(state(&recovered, 1), Some(vec![72; 128]));
}

struct StopOnDrop {
    weak: std::sync::Weak<ShadowStore<Native>>,
    checks: Arc<AtomicUsize>,
}

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        let store = self.weak.upgrade().unwrap();
        assert_eq!(store.read(&0, |value| value.unwrap().byte).unwrap(), 12);
        self.checks.fetch_add(1, Ordering::Relaxed);
    }
}

struct Native {
    byte: u8,
    reject: bool,
    panic: bool,
    _finish: Option<StopOnDrop>,
}

impl Serialize for Native {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        assert!(!self.panic, "deliberate serializer panic");
        if self.reject {
            return Err(serde::ser::Error::custom("deliberate invalid encoding"));
        }
        self.byte.serialize(serializer)
    }
}

impl<'de> serde::Deserialize<'de> for Native {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self { byte: <u8 as serde::Deserialize>::deserialize(deserializer)?, reject: false, panic: false, _finish: None })
    }
}

#[test]
fn rejects_before_io_and_destroys_rejected_value_and_result_after_unlock() {
    let tmp = Temp::new();
    let p = tmp.file("codec");
    let cfg = config(4);
    let s = Arc::new(ShadowStore::<Native>::open(&p, cfg).unwrap());
    s.insert(0, Native { byte: 12, reject: false, panic: false, _finish: None }).unwrap();
    let checks = Arc::new(AtomicUsize::new(0));
    let marker = || StopOnDrop { weak: Arc::downgrade(&s), checks: checks.clone() };
    let failure = s.transaction([0, 1], |_| (
        [Change::set(Native { byte: 98, reject: true, panic: false, _finish: Some(marker()) }), Change::Keep],
        marker(),
    ));
    assert!(failure.is_err());
    assert_eq!(checks.load(Ordering::Relaxed), 2);
    let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = s.insert(0, Native { byte: 77, reject: false, panic: true, _finish: None });
    }));
    assert!(unwind.is_err());
    assert_eq!(s.read(&0, |value| value.unwrap().byte).unwrap(), 12);
    drop(s);
    let s = ShadowStore::<Native>::open(&p, cfg).unwrap();
    assert_eq!(s.read(&0, |value| value.unwrap().byte).unwrap(), 12);
    assert!(s.read(&1, |value| value.is_none()).unwrap());
}

