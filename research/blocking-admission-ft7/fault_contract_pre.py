from bench_pre import *
import struct,zlib
def run(arm):
  width=16384
  for fault in (None,2):
    with TemporaryDirectory(dir=ROOT) as d:
      ctr=Path(d)/'probe.bin'
      leader=b'L'*width
      vals=[bytes([i])*width for i in range(1,4)]
      nextkeys=[b'x'+bytes([48+i]) for i in range(3)]
      suff=b'S'*width
      with serve(arm,directory=d,probe=ctr,fault=fault) as (_,port):
        with client(port) as c,c.makefile('rb') as f, ThreadPoolExecutor(3) as pool:
          fanout=Barrier(4)
          def worker(j):
              with client(port) as conn,conn.makefile('rb') as rx:
                fanout.wait()
                conn.sendall(req(b'SET',b'hot',vals[j])+req(b'SET',nextkeys[j],suff))
                first=rx.readline()
                try: later=rx.readline()
                except ConnectionResetError:
                  assert fault
                  later=b''
                return first,later
          jobs=[pool.submit(worker,j) for j in range(3)]
          c.sendall(req(b'SET',b'hot',leader))
          time.sleep(.08)
          fanout.wait()
          assert f.readline()==b'+OK\r\n'
          results=[j.result() for j in jobs]
          if fault:
            assert all(a.startswith(b'-MISCONF') and b==b'' for a,b in results),results
          else:
            assert all(a==b==b'+OK\r\n' for a,b in results),results
      syncs=struct.unpack('<QQQ',ctr.read_bytes())[0]
      if fault:
        assert syncs==2
        data=(Path(d)/'state.wal').read_bytes()
        assert data[:8]==b'NZSTATE1'
        seq=[]; i=8
        while i<len(data):
          size,inv,crc=struct.unpack_from('<QQI',data,i)
          assert size^inv==2**64-1 and i+20+size<=len(data)
          frame=data[i+20:i+20+size]
          assert zlib.crc32(frame)==crc
          matches=[v for v in [leader,*vals] if frame.endswith(v+b'\0')]
          assert len(matches)==1
          seq.append(matches[0]);i+=20+size
        assert seq and seq[0]==leader and len(set(seq))==len(seq) and i==len(data)
        last=seq[-1]

      with serve('base',directory=d) as (_,port),client(port) as c,c.makefile('rb') as f:
        for k in nextkeys:
          if fault: write(c,f,req(b'GET',k),b'$-1\r\n')
          else: get(c,f,k,suff)
        if fault: get(c,f,b'hot',last)
      print(json.dumps({'arm':arm,'fault_at':fault,'failed_case_frames':len(seq) if fault else None,'syncs':syncs,'reopen_expected':True,'same_connection_suffix_blocked':bool(fault),'independent_commands':4}))
if __name__=='__main__':run(sys.argv[1] if len(sys.argv)>1 else 'group')
