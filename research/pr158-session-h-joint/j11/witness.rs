#[test]
fn h_check_layout() {
    use std::mem::{align_of,offset_of,size_of};
    let h = offset_of!(Counter, histogram);
    let c = offset_of!(Counter, calls);
    let n = offset_of!(Counter, nanos);
    let stride = size_of::<Counter>();
    assert_eq!(stride,(BUCKETS + 4)*8);
    let shared = (0usize..64).step_by(align_of::<Counter>()).map(|p| {
        (0..STRIPES-1).filter(|&i| {
            let x = p+i*stride;
            let a = [x+c,x+n,x+h];
            a.iter().any(|&u| a.iter().any(|&v|u/64 == (v+stride)/64))
        }).count()
    }).collect::<Vec<_>>();
    println!("H-LAYOUT size={} align={} hist={} calls={} nanos={} adjacent(64)={:?}",stride,align_of::<Counter>(),h,c,n,shared);
    if c == 0 {assert!(shared.iter().all(|&v|v==0));}
}
