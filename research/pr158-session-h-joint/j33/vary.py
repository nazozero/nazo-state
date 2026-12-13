"""Apply only to a copy of the pinned H client. Preserve all fixed command schedules."""
from pathlib import Path
src=Path('../sq6-r1/client.rs').read_text()
before='    let op = &a[2];'
after='''    let varying = matches!(a[2].as_str(), "varset" | "varmix" | "limitset");
    let verb = match a[2].as_str() {
        "varset" | "limitset" => "set",
        "varmix" => "mix",
        text => text,
    }.to_owned();
    let op = &verb;'''
assert src.count(before)==1 and src.count('(0..size)')==1
src=src.replace(before,after).replace('(0..size)','(0..(size + usize::from(varying) * epoch))')
Path('tcp/client.rs').write_text(src)
