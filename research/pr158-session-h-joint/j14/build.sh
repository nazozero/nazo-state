#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR H_COMPENSATION_COST LD_PRELOAD
source build-fn.sh
control(){
    local a=$1
    mkdir "test-$a"
    tar -C "$a" --exclude='target*' -cf - .|tar -C "test-$a" -xf -
    cat <<'EOF' >>"test-$a/src/byte_memory/usage.rs"
#[test]
fn h_previous_footprint_and_layout() {
    use std::mem::size_of;
    let mut db=super::ByteStore::new(2);
    let held=db.memory_usage();
    println!("H-sizes {} {} {} {} {} {}",size_of::<TableLock>(),size_of::<super::Shard>(),size_of::<TableWrite>(),size_of::<TableEdit>(),size_of::<Totals>(),held.allocated_bytes);
    let key=b"cold";
    db.set(key,&[1;68]);
    db.set(key,b"x");
    {
        let r=std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _edit=db.shards[0].table.get_mut();
            panic!("controlled");
        }));
        assert!(r.is_err());
    }
    assert_eq!(db.memory_usage().payload_bytes,key.len()+1);
    assert_eq!(db.take(key).unwrap(),b"x");
    let word=vec![0;258];
    db.set(&word,&[3;2048]);
    let early=db.memory_usage();
    assert!(early.allocated_bytes>held.allocated_bytes);
    db.set(&word,&[4;2047]);
    assert_eq!(db.memory_usage().payload_bytes,word.len()+2047);
    db.set(&word,b"");
    assert!(db.take(&word).unwrap().is_empty());
    assert_eq!(db.memory_usage().payload_bytes,0);
    assert_eq!(db.memory_usage().keys,0);
    assert!(db.memory_usage().allocated_bytes>=held.allocated_bytes);
    assert!(db.memory_usage().peak_bytes>=early.allocated_bytes);
}
EOF
    (cd "test-$a";cargo test --locked -j4 -p nazo-state --lib --test byte_memory --test compact_refill --test compact_deadline --test ttl -- --test-threads=2 --show-output)
}
kids=()
date -u
for a in sum last sumlast slot;do (build "$a") >"out/release-$a.log" 2>&1 &kids+=("$!");done
for a in exact sum last sumlast slot;do (control "$a") >"out/check-$a.log" 2>&1 &kids+=("$!");done
status=0
for p in "${kids[@]}";do wait "$p" || status=1;done
echo "$status" >built
test "$status" = 0
sha256sum bin/* cases.py watch8.rs driver.rs run.py >out/links.txt
for f in bin/*;do echo "$f";readelf -n "$f"|grep 'Build ID'||echo none;done >out/ids.txt
date -u
for a in exact sum last sumlast slot;do
    grep -m1 H-sizes "out/check-$a.log"
    nm -S -C "bin/$a-direct" |grep -E '(Table>::memory_usage|ByteStore>::take$|ByteStore>::store_bytes$|usage::TableWrite as core.*drop$)' || :
done >out/layout.txt
echo 0 >checked
