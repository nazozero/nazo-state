values=[bytes((i*73+j*31)%256 for j in range(4096)).hex().encode() for i in range(256)]
def verify(out):
    seen=set()
    with out.open('rb') as f:
        for line in f:
            k,v,t=line.rstrip(b'\n').split(b'\t')
            i=int.from_bytes(bytes.fromhex(k.decode()),'little')*pow(0x9e3779b97f4a7c15,-1,1<<64)%(1<<64)
            assert len(k)==16 and i<8192 and i not in seen and t==b'-' and v==values[i%256]
            seen.add(i)
    assert len(seen)==8192
