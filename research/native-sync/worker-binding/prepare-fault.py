#!/usr/bin/env python3
"""Adapt the prior C fault actor to select two real worker WALs."""
from pathlib import Path
import sys

original=Path(sys.argv[1]).read_text()
output=Path(sys.argv[2])
i=original.index("fn pair(")
j=original.index("fn main()",i)
actor='''fn pair(store: &Store, path: &Path) -> [u32; 2] {
    let before = sizes(path);
    store.insert(0,0).unwrap();
    let after_a = sizes(path);
    let a = (0..4).find(|&i| before[i] != after_a[i]).unwrap();
    thread::scope(|scope| scope.spawn(|| store.insert(1,0).unwrap()).join().unwrap());
    let after_b = sizes(path);
    let b = (0..4).find(|&i| after_a[i] != after_b[i]).unwrap();
    assert_ne!(a,b);
    fs::write(path.join("pair"), format!("0 1 {a} {b}\\n")).unwrap();
    [0,1]
}

'''
s=original[:i]+actor+original[j:]
a=s.index("        store.transaction([keys[1], keys[0]]")
b=s.index("        let after_b = sizes(&path);",a)
body=s[a:b]
assert ")?" in body
body=body.replace("        store.transaction(", "        thread::scope(|scope| scope.spawn(|| store.transaction(",1)
body=body.replace("        })?;", "        })).join().unwrap())?;",1)
s=s[:a]+body+s[b:]
output.write_text(s)

