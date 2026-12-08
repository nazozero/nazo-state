use serde::{Serialize, Serializer};
use std::{
    hint::black_box,
    time::{Duration, Instant, SystemTime},
};
struct Bytes<'a>(&'a [u8]);
impl Serialize for Bytes<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(self.0)
    }
}
#[derive(Serialize)]
enum Op<'a> {
    Put {
        key: Bytes<'a>,
        value: Bytes<'a>,
        expires_at: Option<SystemTime>,
    },
}
fn encode(k: &[u8], v: &[u8], exp: Option<SystemTime>, reserve: bool) -> Vec<u8> {
    let ops = [Op::Put {
        key: Bytes(k),
        value: Bytes(v),
        expires_at: exp,
    }];
    let buf = if reserve {
        Vec::with_capacity(postcard::experimental::serialized_size(&ops[..]).unwrap())
    } else {
        Vec::new()
    };
    postcard::to_extend(&ops[..], buf).unwrap()
}
fn main() {
    let exp = SystemTime::UNIX_EPOCH + Duration::new(2_000_000_000, 700_000_000);
    for n in [32, 4096, 16384, 524288] {
        let k = b"key:00042";
        let v = vec![42; n];
        let loops = (64 * 1024 * 1024 / n).clamp(128, 100_000);
        for stamp in [None, Some(exp)] {
            let a = encode(k, &v[..], stamp, false);
            let b = encode(k, &v[..], stamp, true);
            assert_eq!(a, b);
            println!(
                "size={n} ttl={} frame={} vs capacities {}/{}",
                stamp.is_some(),
                a.len(),
                a.capacity(),
                b.capacity()
            );
            for r in 0..6 {
                for reserve in [r % 2 == 1, r % 2 != 1] {
                    let start = Instant::now();
                    for _ in 0..loops {
                        black_box(encode(
                            black_box(k),
                            black_box(&v),
                            black_box(stamp),
                            reserve,
                        ));
                    }
                    println!(
                        "{n} {} {reserve} {r} {}",
                        stamp.is_some(),
                        start.elapsed().as_nanos() / loops as u128
                    );
                }
            }
        }
    }
}
