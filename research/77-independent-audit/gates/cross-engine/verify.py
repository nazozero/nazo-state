"""Independently verify archived external ACKs, recovered keys and payload digests."""
import argparse
import gzip
import hashlib
import json
import struct
import zipfile
from pathlib import Path

MASK=(1<<64)-1

def fnv(data):
    result=0xcbf29ce484222325
    for b in data:
        result=((result^b)*0x100000001b3)&MASK
    return result

def expected_payload(index,seq):
    data=bytearray(b'NZCRSH08'+struct.pack('<QQ',index,seq))
    state=seq^(index<<17)
    while len(data)<248:
        state=(state+0x9e3779b97f4a7c15)&MASK
        state=((state^(state>>30))*0xbf58476d1ce4e5b9)&MASK
        state=((state^(state>>27))*0x94d049bb133111eb)&MASK
        state^=state>>31
        data.extend(struct.pack('<Q',state))
    return data+struct.pack('<Q',fnv(data))

p=argparse.ArgumentParser(description=__doc__)
p.add_argument('archive',type=Path)
p.add_argument('--run',type=int,required=True)
p.add_argument('--artifact',type=int,required=True)
args=p.parse_args()
z=zipfile.ZipFile(args.archive)
get=lambda k:json.loads(z.read(k))
s=get('crash/summary.json')
assert s['verified'] and s['planned_cases']==s['passed']==12 and s['failed']==s['unrun']==0
b=get('acceptance-build.json'); refs=get('reference-build.json')
assert b['git_head']=='ce9613752e4dcde5eaca050302e612e53300a7e2' and b['git_status']==''
assert b==s['build_receipt'] and refs==s['reference_build']
assert s['source_sha256_before']==s['source_sha256_after']==b['sources']
assert s['binary']['sha256']==b['binaries']['acceptance-crash']['sha256']
for k in ['redis','valkey']:
    assert refs['servers'][k]['binary_sha256']==s['server_binaries'][k]['sha256']
cells=[]
for engine in ('nazo','kevy','redis','valkey'):
    for cut in (17,257,4097):
        path=f'crash/{engine}-ack{cut}/'
        rec=get(path+'receipt.json')
        tail=get(path+'recovery.stdout.json')
        ledger=get(path+'acknowledged.json')
        raw=gzip.decompress(z.read(path+'writer.stdout.gz'))
        assert hashlib.sha256(raw).hexdigest()==rec['writer_stdout_sha256']
        line0,*other=raw.split(b'\n')
        assert json.loads(line0.removeprefix(b'READY '))==rec['writer_configuration']
        incomplete=other.pop()
        assert incomplete.hex()==rec['trailing_incomplete_record_hex']
        n=len(other)
        assert n>=cut and all(line==f'ACK {(seq-1)%32} {seq}'.encode() for seq,line in enumerate(other,1))
        last=[0]*32
        for seq in range(1,n+1):last[(seq-1)%32]=seq
        assert ledger==dict(acknowledged_count=n,last_by_key=last)
        assert rec['acknowledged_count']==tail['acknowledged_count']==n
        assert rec['kill']['owner_returncode']==-9 and rec['kill']['observed_ack_count_at_signal']==cut
        assert rec['recovery_returncode']==0 and rec['verified'] and tail['verified']
        assert tail['keys']==len(tail['recovered'])==32 and tail['payload_bytes']==256
        advanced=[]
        for k,e in enumerate(tail['recovered']):
            v=e['recovered_sequence']
            assert e['key']==k and e['acknowledged_sequence']==last[k]
            if v is None:
                assert last[k]==0
            else:
                assert (v-1)%32==k and last[k]<=v<=n+1
                payload=expected_payload(k,v)
                assert e['payload_checksum']==f'{fnv(payload[:-8]):016x}'
                if v>last[k]:
                    advanced.append(k)
        assert advanced==rec['unacknowledged_values_recovered']
        cfg=rec['writer_configuration']
        if engine in ('redis','valkey'):
            assert cfg['appendfsync']=='always' and cfg['appendonly']=='yes' and cfg['auto-aof-rewrite-percentage']=='0'
        cells.append(dict(engine=engine,cut=cut,ack_count=n,keys=32,unacknowledged_keys=advanced))
out=dict(frozen=b['git_head'],run=args.run,artifact=args.artifact,
         artifact_sha256=hashlib.sha256(args.archive.read_bytes()).hexdigest(),
         helper=b['binaries']['acceptance-crash']['sha256'],official_servers={k:{kk:v[kk] for kk in ('commit','source_tree','binary_sha256')} for k,v in refs['servers'].items()},
         registry_archives=len(b['registry']), filesystem=z.read('identity.txt' if 'identity.txt' in z.namelist() else 'filesystem.txt').decode().splitlines()[-1],
         complete_ack_records=sum(c['ack_count'] for c in cells),per_key_recovery_records=sum(c['keys'] for c in cells),cases=cells,
         fixed_rustsec=get('rustsec/rustsec-lock-review.json')['summary'] if 'rustsec/rustsec-lock-review.json' in z.namelist() else None)
print(json.dumps(out,indent=2))
