"""Nazo-specific intervention. All table insertions occur on the same coordinator."""
from pathlib import Path
import sys
s=Path(sys.argv[1]).read_text()
def sub(a,b):
    global s
    assert s.count(a)==1
    s=s.replace(a,b)
sub('fn histogram()', '''fn allocate_range(part:usize,count:usize) -> Vec<Vec<u8>> {
    (part*count..(part+1)*count).map(|i|{
        let mut value=vec![0x6e;64];
        value[..16].copy_from_slice(&key(i)); value[16]=0; value
    }).collect()
}
fn histogram()''')
sub('''    if producer == "central" {
        engine.seed(0, n);
    }''','''    assert!(matches!(engine, Engine::Nazo(_)));
    // The same temporary list of owned buffers is built on every arm. Only
    // the thread materializing each partition changes. The coordinator
    // serially inserts all payloads with identical keys and insertion order.
    let pools=std::sync::Mutex::new(vec![Vec::<Vec<u8>>::new();workers]);
    if producer=="central" {
        for (part,pool) in pools.lock().unwrap().iter_mut().enumerate(){
            *pool=allocate_range(part,count);
        }
    }
    let allocated=Barrier::new(workers+1); let seeded=Barrier::new(workers+1);''')
sub('handles.push(scope.spawn', 'let (pools,allocated,seeded)=(&pools,&allocated,&seeded);\n            handles.push(scope.spawn')
sub('eng.seed(part * count, count);','pools.lock().unwrap()[part]=allocate_range(part,count);')
sub('let mut h = histogram();','allocated.wait(); seeded.wait();\n                let mut h = histogram();')
sub('''        ready.wait();
        let before = usage();''','''        allocated.wait();
        let Engine::Nazo(s)=&engine else { unreachable!() };
        for (part,bufs) in pools.lock().unwrap().drain(..).enumerate() {
            assert_eq!(bufs.len(),count);
            for (j,buf) in bufs.into_iter().enumerate() {
                assert!(s.insert(key(part*count+j),buf).is_none());
            }
        }
        seeded.wait(); ready.wait();
        let before = usage();''')
Path(sys.argv[2]).write_text(s)
