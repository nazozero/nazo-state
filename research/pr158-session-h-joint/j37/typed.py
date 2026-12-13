"""Construct a typed client copy. The plain panel keeps the unmodified J33 TCP executable."""
from pathlib import Path
s=Path('../joint33/tcp/client.rs').read_text()
def change(a,b):
    global s
    assert s.count(a)==1,(a,s.count(a))
    s=s.replace(a,b)
change('            for (k, x) in keys.iter().zip(&values) {\n                let mut q = b"*3',r'''            let mixed=op.starts_with("mixed");
            let width=if op.ends_with("16"){16}else{4};
            assert!(size>0);
            for (i,(k,x)) in keys.iter().zip(&mut values).enumerate() {
                if mixed && i%4==0 {
                    let mut q=b"*3\r\n$4\r\nSADD\r\n".to_vec();
                    bulk(k.as_bytes(),&mut q);bulk(x,&mut q);
                    exec(&mut s,&q,b":1\r\n",&mut buf);
                    continue;
                }
                if mixed && i%4==1 {continue;}
                if !mixed || i%4==2{x[0]=255;}
                let mut q = b"*3''')
start=s.index('                    match op.as_str()')
end=s.index('                }\n                blocks.push',start)
s=s[:start]+r'''                    q.extend(format!("*{}\r\n$4\r\nMGET\r\n",width+1).as_bytes());
                    r.extend(format!("*{width}\r\n").as_bytes());
                    for x in 0..width {
                       let k=(i+x)&255;
                       bulk(keys[k].as_bytes(),&mut q);
                       if mixed && k%4 < 2 {r.extend(b"$-1\r\n");}else{bulk(&values[k],&mut r);}
                    }
'''+s[end:]
change('            for (k, x) in keys.iter().zip(&values) {',r'''            for (i,(k,x)) in keys.iter().zip(&values).enumerate() {
                if mixed && i%4==0 {
                    let mut q=b"*3\r\n$9\r\nSISMEMBER\r\n".to_vec();
                    bulk(k.as_bytes(),&mut q);bulk(x,&mut q);
                    exec(&mut s,&q,b":1\r\n",&mut buf);
                    continue;
                }''')
change('                bulk(x, &mut r);',r'''                if mixed && i%4==1{r.extend(b"$-1\r\n");}else{bulk(x, &mut r);}''')
change('            let mut buf = vec![0; (size + 64) * p * 4 + 65536];','            let mut buf = vec![0; (size + 64) * p * 16 + 65536];')
Path('tcp/typed.rs').write_text(s)
r=Path('../joint33/tcp/run.py').read_text()
assert r.count("['./client',addr,op,")==1
Path('tcp/run.py').write_text(r.replace("['./client',addr,op,","['./typed' if op.startswith(('mixed','binary')) else './client',addr,op,"))
