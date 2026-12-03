// Test-only; module imported by the build script installs the local allocator.
use std::alloc::{alloc,alloc_zeroed,dealloc,realloc,Layout};
fn main(){
    let mut handles=Vec::new();
    for align in [1,8,16,64,4096] { for size in [1,1024,1032,1033,4096,8192] {
        let l=Layout::from_size_align(size,align).unwrap();
        unsafe {
            let p=alloc_zeroed(l);assert!(!p.is_null());assert_eq!(p.addr()%align,0);
            for idx in 0..size {assert_eq!(*p.add(idx),0);*p.add(idx)=0x5a;}
            let large=size+4096;let q=realloc(p,l,large);assert!(!q.is_null());assert_eq!(q.addr()%align,0);
            assert!((0..size).all(|i|*q.add(i)==0x5a));
            let q=realloc(q,Layout::from_size_align(large,align).unwrap(),1);assert!(!q.is_null());
            assert_eq!(*q,0x5a);assert_eq!(q.addr()%align,0);dealloc(q,Layout::from_size_align(1,align).unwrap());
        }
        // Vec is Send; transfer ownership across the thread boundary without moving a raw pointer.
        let data=vec![0x5a_u8;size];
        handles.push(std::thread::spawn(move || {assert!(data.iter().all(|v|*v==0x5a));drop(data);}));
    }}
    for h in handles {h.join().unwrap();}
    unsafe {let l=Layout::new::<u64>();let p=alloc(l);assert!(!p.is_null());dealloc(p,l);}
    println!("PASS alignment, zeroing, grow/shrink across domains, contents, cross-thread Drop");
}
