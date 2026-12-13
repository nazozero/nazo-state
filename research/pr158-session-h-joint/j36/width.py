"""Extend the verified Native client only for separate width/type experiments."""
from pathlib import Path
s=Path('embedded.rs').read_text()
def cut(a,b,t):
    global s
    start=s.index(a)
    end=s.index(b,start+len(a))
    s=s[:start]+t+s[end:]
cut('    assert!(matches!(op,','    #[cfg(not(native_only))]\n    let service','''    let mut variant=op.split('-');
    let mode=variant.next().unwrap();
    let width=variant.next().unwrap().parse::<usize>().unwrap();
    let shards=variant.next().unwrap().parse::<usize>().unwrap();
    let store = ByteStore::new(shards);
''')
cut('                let values =','                let mut lat','''                let mut expected=Vec::new();
                for (i,k) in keys.iter().enumerate() {
                   let row = match (mode,i % 8) {
                      ("mixed",0) => {assert_eq!(db.sadd(k,&[b"s"]).unwrap(),1);None}
                      ("mixed",1) => None,
                      ("mixed",2) => {db.set(k,b"").unwrap();Some(Vec::new())}
                      ("mixed",3)|("binary",_) => {let mut v=vec![i as u8;size];v[0]=255;db.set(k,&v).unwrap();Some(v)}
                      _ => {let v=vec![i as u8;size];db.set(k,&v).unwrap();Some(v)}
                   };
                   expected.push(row);
                }
                let mk=(0..64).map(|start|{
                    let ids=(0..width).map(|j|(start+if mode=="alias"{j%2}else{j})&63).collect::<Vec<_>>();
                    (ids.iter().map(|&i|keys[i].as_slice()).collect::<Vec<_>>(),
                     ids.iter().map(|&i|expected[i].as_deref()).collect::<Vec<_>>())
                }).collect::<Vec<_>>();
''')
cut('                let writes =','                    if !timed {','''                let run = |batch: usize, timed: bool| {
                    let one = |i:usize| {
                       let (q,want)=&mk[((batch*16+i)*37+3)&63];
                       let got=db.mget(q).unwrap();
                       assert_eq!(got.len(),want.len());
                       for (v,r) in got.into_iter().zip(want) {assert_eq!(v.as_deref(),*r);}
                    };
''')
cut('                for (ix, key) in get.iter().enumerate()','                (lat, after','''                for (i,key) in keys.iter().enumerate() {
                    let old = db.get(key);
                    if mode=="mixed" && i%8==0 {assert!(old.is_err());}
                    else{assert_eq!(old.unwrap(),expected[i]);}
                }
''')
Path('wide/embedded.rs').write_text(s)
