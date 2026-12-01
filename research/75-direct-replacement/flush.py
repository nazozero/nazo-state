#!/usr/bin/env python3
"""Create a single A/B ELF from bridge.rs, with the flush policy as a runtime flag."""
import argparse
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument("source", type=Path)
p.add_argument("out", type=Path)
a = p.parse_args()
text = a.source.read_text()


def replace(before, after):
    global text
    assert text.count(before) == 1, before
    text = text.replace(before, after)


replace("fn connection(stream: TcpStream, engine: &impl Engine) -> io::Result<()> {", """
// Only defer for a complete canonical fixed-width GET already in this buffer.
// Other valid forms still use the general parser and flush immediately.
fn next_get_is_buffered(buffer: &[u8]) -> bool {
    const HEADER: &[u8] = b"*2\\r\\n$3\\r\\nGET\\r\\n$16\\r\\n";
    let end = HEADER.len() + 16;
    buffer.starts_with(HEADER) && buffer.get(end..end + 2) == Some(b"\\r\\n")
}

fn connection(stream: TcpStream, engine: &impl Engine, coalesce: bool) -> io::Result<()> {""")
replace("    while let Some(n)", "    let mut commands = 0u64;\n    let mut writes = 0u64;\n    while let Some(n)")
replace("        reply.clear();\n        match", "        commands += 1;\n        match")
replace("        reader.get_mut().write_all(&reply)?;\n    }\n    Ok(())", """
        if !coalesce || reply.len() >= 32 * 1024 || !next_get_is_buffered(reader.buffer()) {
            reader.get_mut().write_all(&reply)?;
            writes += 1;
            reply.clear();
        }
    }
    assert!(reply.is_empty());
    eprintln!("flush {commands} {writes}");
    Ok(())""")
replace("fn serve(port: u16, engine: impl Engine)", "fn serve(port: u16, engine: impl Engine, coalesce: bool)")
replace("connection(stream, engine.as_ref())", "connection(stream, engine.as_ref(), coalesce)")
replace("    match engine.as_str()", "    let coalesce = args.next().as_deref() == Some(\"coalesce\");\n    match engine.as_str()")
replace("Nazo::with_shards(0, 256))", "Nazo::with_shards(0, 256), coalesce)")
replace("with_ttl_reaper_manual())?,", "with_ttl_reaper_manual())?,\n            coalesce,")
a.out.write_text(text)

