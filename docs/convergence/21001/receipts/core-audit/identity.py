"""Check the exact preserved byte spans from three immutable Git trees."""
import hashlib, json, subprocess, sys
from pathlib import Path

repo = sys.argv[1]
old = '89df60b57653f0ac139e5770e752e524cf85a49d'
base = 'ed12cff7f682729ae020bfb4974e022b6c8030c6'
cand = 'c0e4b1f21f1eb214c9b0a956e886fdca0f468d61'
def git(*args): return subprocess.check_output(['git','-C',repo,*args])
def blob(ref,path): return git('show',ref+':'+path)
def oid(ref,path): return git('rev-parse',ref+':'+path).decode().strip()
def sha(data): return hashlib.sha256(data).hexdigest()
def span(text,start,end): return text[text.index(start):text.index(end,text.index(start)+len(start))]
out={'base_81':old, 'prepared_mget_base':base, 'frozen':cand, 'identical_blobs':{}, 'preserved_spans':{}}
for path in ('Cargo.toml','Cargo.lock','rust-toolchain.toml','crates/nazo-state-server/Cargo.toml','src/clock.rs','src/journal.rs','src/commit.rs'):
    assert len({oid(ref,path) for ref in (old,base,cand)})==1
    out['identical_blobs'][path]={'git_blob':oid(cand,path),'sha256':sha(blob(cand,path))}
out['service_tree'] = oid(cand,'crates')
assert out['service_tree']==oid(base,'crates')
for path in ('src/store.rs','src/durable.rs','src/lib.rs'):
    before=blob(base,path); assert blob(old,path)==before
    after=blob(cand,path)
    if path=='src/store.rs':
        prefix=b'mod batch;\npub use batch::{MAX_WRITE_KEYS, TooManyWriteKeys};\n\n'
        assert after.startswith(prefix); restored=after[len(prefix):]
    if path=='src/durable.rs':
        blocks=[span(after,b'    /// Atomically replace owned values,',b'    /// Commit all declared changes'),span(after,b'impl From<TooManyWriteKeys> for io::Error {',b'fn encode_operation')]
        restored=after
        for block in blocks: restored=restored.replace(block,b'',1)
        restored=restored.replace(b'Store, SweepStats, TooManyWriteKeys};',b'Store, SweepStats};',1)
        for name,start,end in [('operation_encoding_shape',b'#[derive(Serialize, Deserialize)]\nenum Operation',b'/// A typed store whose'),('replay_open_at',b'    fn open_at(',b'    #[inline]\n    fn times('),('static_transaction',b'    /// Commit all declared changes',b'    /// Replace accumulated history'),('single_change_append',b'    fn change<R>(',b'    fn healthy(')]:
            span_c=span(after,start,end)
            assert span_c==span(before,start,end)
            out['preserved_spans'][name]={'bytes':len(span_c),'sha256':sha(span_c)}
    if path=='src/lib.rs':
        start=b'pub use store::{'; end=b'\n\n#[cfg(feature = "persistence")]'
        restored=after.replace(span(after,start,end),span(before,start,end),1)
        old_tokens=set(span(before,start,end).split(b'{',1)[1].replace(b'};',b'').replace(b'\n',b'').replace(b' ',b'').split(b','))
        new_tokens=set(span(after,start,end).split(b'{',1)[1].replace(b'};',b'').replace(b'\n',b'').replace(b' ',b'').split(b','))
        assert new_tokens-old_tokens=={b'MAX_WRITE_KEYS',b'TooManyWriteKeys'} and old_tokens<=new_tokens
    assert restored==before
    out['preserved_spans'][path+'_before_additions']={'bytes':len(before),'sha256':sha(before),'base_blob':oid(base,path),'candidate_blob':oid(cand,path)}
print(json.dumps(out,indent=2))
