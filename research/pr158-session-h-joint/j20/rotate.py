"""Add a no-repeated-verb workload to the original response-checking client."""
from pathlib import Path
p=Path('../sq6-r1/client.rs')
s=p.read_text()
mark='                        "ping" => {'
assert s.count(mark)==1
s=s.replace(mark,r'''                        "rotate" => {
                            let verbs = [b"GeT".as_slice(),b"exists",b"STRLEN",b"pTTl"];
                            let j=t%verbs.len();
                            q.extend(b"*2\r\n");
                            bulk(verbs[j],&mut q);
                            bulk(keys[i].as_bytes(),&mut q);
                            match j {
                                0=>bulk(&values[i],&mut r),
                                1=>r.extend(b":1\r\n"),
                                2=>write!(&mut r,":{}\r\n",size).unwrap(),
                                _=>r.extend(b":-1\r\n"),
                            }
                        }
'''+mark)
Path('tcp/rotate.rs').write_text(s)
s=Path('tcp/run.py').read_text()
s=s.replace("['./client',addr,op","['./rotate' if op=='rotate' else './client',addr,op")
s=s.replace("'cpu168','cpu170','cpu172','cpu174'","'cpu138','cpu137','cpu148','cpu143'")
assert "'./rotate'" in s
mark="if __name__=='__main__':"
assert s.count(mark)==1
s=s.replace(mark,"panel.append(('rotate',16,16,64,90))\n"+mark)
Path('tcp/run.py').write_text(s)
