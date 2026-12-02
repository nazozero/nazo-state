"""Directed native open, kill, correlated corruption, rollback and export checks."""
import os
import subprocess as sp
import sys
import tempfile
from pathlib import Path
from transcode import convert, header, MAGIC

work=Path(sys.argv[1]).resolve()
lib=work/"eio.so"
sp.run(["cc","-shared","-fPIC","-Wall",str(Path(__file__).with_name("eio.c")),"-ldl","-o",lib],check=True)
with tempfile.TemporaryDirectory(dir=work) as td:
    root=Path(td)
    def cmd(form,mode,value,db): return [work/("probe-"+form),mode,value,db]
    def show(form,p,ok=True):
        r=sp.run(cmd(form,"show","seq",p),capture_output=True,text=True)
        if ok: assert r.returncode == 0, r.stderr
        else: assert r.returncode != 0 and "InvalidData" in r.stderr,r.stderr
        return r.stdout.strip()
    empty="[None, None, None]"
    first="[Some([17]), Some([34]), None]"
    last="[Some([17]), None, Some([51])]"
    for f in ["v1","f12"]:
        src=root/("src"+f);src.mkdir()
        sp.run(cmd(f,"tx","bulk",src),check=True)
        assert show(f,src)==last
        raw=(src/"state.wal").read_bytes()
        # Same-schema adapter compatibility both ways, all real call inputs identical.
        seq=root/("seq"+f);seq.mkdir();sp.run(cmd(f,"tx","seq",seq),check=True)
        assert (seq/"state.wal").read_bytes()==raw
        assert sp.check_output(cmd(f,"show","bulk",seq),text=True).strip()==last
        alt="f12" if f=="v1" else "v1"
        dst=root/("dst"+f);dst.mkdir()
        assert convert(src/"state.wal",dst/"state.wal",alt)==(2,0)
        assert show(alt,dst)==last
        assert convert(dst/"state.wal",dst/"back",f)==(2,0)
        assert (dst/"back").read_bytes()==raw
        try: convert(src/"state.wal",dst/"back",alt)
        except FileExistsError: pass
        else: raise AssertionError("destination clobbered")
        assert (dst/"back").read_bytes()==raw
        assert show(alt,src,False)==""
        scratch=root/("cut"+f);scratch.mkdir(); wal=scratch/"state.wal"
        hsize=20 if f=="v1" else 12
        first_end=8+hsize+int.from_bytes(raw[8:8+(8 if f=="v1" else 4)],"little")
        for cut in range(8,len(raw)+1):
            wal.write_bytes(raw[:cut]); expected=empty if cut<first_end else first if cut<len(raw) else last
            assert show(f,scratch)==expected
            assert wal.stat().st_size==(8 if cut<first_end else first_end if cut<len(raw) else len(raw))
        for pos in [8,first_end-1,first_end,len(raw)-1]:
            bad=bytearray(raw);bad[pos]^=1;wal.write_bytes(bad)
            show(f,scratch,False);assert wal.read_bytes()==bad
            failed=dst/"must-not-publish"
            try: convert(wal,failed,alt)
            except ValueError: pass
            else: raise AssertionError("bad file accepted")
            assert not failed.exists()
        wal.write_bytes(raw[:-1]); assert convert(wal,dst/"partial",alt)==(1,len(raw)-1-first_end)
        # A complete missing tail is indistinguishable from stopping earlier.
        wal.write_bytes(raw[:first_end]);assert show(f,scratch)==first
        # A coordinated pair can inflate length beyond EOF while retaining its complement.
        bad=bytearray(raw);bad[8+3]^=64;bad[8+3+8]^=64;wal.write_bytes(bad)
        assert show(f,scratch)==empty
        if f=="f12":
            # MAX-tag escape extension with bad complement/noncanonical length rejects;
            # a valid 4-GiB-minus-one header followed by true EOF is a short tail.
            from struct import pack
            ext=header(f,(1<<32)-1,0);wal.write_bytes(MAGIC[f]+ext);assert show(f,scratch)==empty
            for tail in [pack("<QQ",7,(1<<64)-8),pack("<QQ",1<<32,0)]:
                wal.write_bytes(MAGIC[f]+ext[:12]+tail);show(f,scratch,False)
        crash=root/("crash"+f);crash.mkdir()
        child=sp.Popen(cmd(f,"ackwait","bulk",crash),stdout=sp.PIPE,text=True)
        try: assert child.stdout.readline()=="ACK\n"
        finally: child.kill();child.wait()
        assert show(f,crash)==first
        fail=root/("eio"+f);fail.mkdir()
        out=sp.check_output(cmd(f,"fault","bulk",fail),env={**os.environ,"LD_PRELOAD":str(lib)},text=True)
        assert out.strip()=="ERR poisoned" and show(f,fail)==first
        print(f"{f} real_open_prefixes={len(raw)-7} verified_whole_tx=2 complete_corruption=4 exact_roundtrip=1 dual_schema=1 post_ack_kill=1 post_sync_EIO_poison=1 false_short_pair=1 missing_whole_tail=1")
