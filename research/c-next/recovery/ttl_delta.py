"""Disposable experiment on the checkout exported by reproduce.py prepare. Requires Linux."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

stage=Path(sys.argv[1]).resolve()
here=Path(__file__).resolve().parent
assert (stage/"generation").read_text()=="explicit"
witness=(here/"delta_witness.rs").read_bytes()
results={}
with tempfile.TemporaryDirectory(dir=stage) as temp:
    tmp=Path(temp)
    for arm in ["full","delta"]:
        source=tmp/arm
        shutil.copytree(stage/"new",source)
        code=source/"src/durable.rs"
        if arm=="delta":
            text=code.read_text()
            target="            if let Some(body) = bytes.strip_prefix(&RENEW) {"
            assert text.count(target)==1
            text=text.replace(target,"""            if let Some(body) = bytes.strip_prefix(&[1, 3]) {
                let ((key, deadline), rest) = postcard::take_from_bytes::<(K, Option<SystemTime>)>(body).map_err(codec_error)?;
                if !rest.is_empty() { return Err(invalid("trailing delta bytes")); }
                let deadline = deadline.map(|d| monotonic.checked_add(d.duration_since(wall).unwrap_or_default())
                    .ok_or_else(|| invalid("deadline exceeds monotonic range"))).transpose()?;
                if !inner.set_expiration(&key, deadline) { return Err(invalid("no live renewal base")); }
                return Ok(());
            }
"""+target)
            marker="postcard::to_stdvec(&(RENEW, key, value, deadline))"
            assert text.count(marker)==1
            code.write_text(text.replace(marker,"postcard::to_stdvec(&([1u8, 3u8], key, deadline))"))
        (source/"examples/delta_witness.rs").write_bytes(witness)
        target=tmp/("target-"+arm)
        subprocess.run(["cargo","build","--quiet","--release","--locked","--features","persistence","--example","delta_witness"],cwd=source,env={**os.environ,"CARGO_TARGET_DIR":str(target)},check=True)
        exe=target/"release/examples/delta_witness"
        results[arm]={mode:subprocess.check_output([exe,tmp/(arm+mode),mode],text=True).strip() for mode in ["plain","reject","late","checkpoint","delete"]}
assert "open=true" in results["full"]["late"] and "open=false" in results["delta"]["late"]
assert "renewal_ack=false unchanged_wal=true" in results["full"]["reject"] and "renewal_ack=true unchanged_wal=false" in results["delta"]["reject"]
assert "decodes=3" in results["full"]["plain"] and "decodes=2" in results["delta"]["plain"]
print(json.dumps(results,indent=2))
