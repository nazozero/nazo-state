"""Isolated TCP unit-counter experiment on the #145 server."""
from pathlib import Path
import sys
path=Path(sys.argv[1])/"crates/nazo-state-server/src/engine.rs"
code=path.read_text()
anchor='fn counter(\n'
assert code.count(anchor)==1
code=code.replace(anchor,'''// The RESP reply and the physical value both use canonical decimal digits.
// Limit this factor to magnitudes whose unit change always fits a signed i64.
fn emit_unit(out: &mut Vec<u8>, input: &[u8], inc: bool) -> bool {
    let (neg, digits) = match input {
        [b'-', rest @ ..] => (true, rest),
        _ => (false,input),
    };
    if digits.is_empty() || digits.len() > 18 || digits[0] == b'0'
        || !digits.iter().all(u8::is_ascii_digit) { return false; }
    let up = inc != neg;
    if !up && digits == b"1" {
        out.extend_from_slice(b":0\\r\\n");
        return true;
    }
    out.reserve(digits.len()+5);
    out.push(b':');
    if neg { out.push(b'-'); }
    let start=out.len();
    out.extend_from_slice(digits);
    if up {
        let mut carry=true;
        for v in out[start..].iter_mut().rev() {
            if *v < b'9' { *v += 1; carry=false; break; }
            *v=b'0';
        }
        if carry {out[start]=b'1';out.push(b'0');}
    } else {
        for v in out[start..].iter_mut().rev() {
            if *v > b'0' { *v -= 1; break; }
            *v=b'9';
        }
        if out[start]==b'0' {
            out.copy_within(start+1..,start);
            out.pop();
        }
    }
    out.extend_from_slice(b"\\r\\n");
    true
}
'''+anchor)
anchor='        let current = old.map_or(Ok(0), |entry| number(entry.value.as_ref()));'
assert code.count(anchor)==1
code=code.replace(anchor,'''        let start=out.len();
        if let Some(entry)=old && matches!(delta,-1|1)
            && emit_unit(out,entry.value.as_ref(),(delta>0)!=subtract) {
            return (Change::Put {value:&out[start+1..out.len()-2],expires_at:entry.expires_at},());
        }
'''+anchor)
path.write_text(code)
