#!/usr/bin/env python3
"""Compare the exact two RESP length parsers without compiling unrelated modules."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess


def function(source, name, indent=""):
    start = source.index(indent + "fn " + name + "(")
    end = source.index("\n" + indent + "}", start) + len(indent) + 2
    return source[start:end]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--parent", required=True, type=Path)
    parser.add_argument("--candidate", required=True, type=Path)
    parser.add_argument("--rustc", required=True)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    parent, candidate = args.parent.read_text(), args.candidate.read_text()
    tests = "\n".join("    #[test]\n" + function(candidate, name, "    ") for name in [
        "bounded_headers_keep_all_prefixes_and_stop_before_the_next_frame",
        "bounded_headers_preserve_late_digit_errors_and_the_scan_limit",
    ])
    modules = []
    for name, source in [("parent", parent), ("candidate", candidate)]:
        extracted = function(source, "header").replace("fn header(", "pub(super) fn header(", 1)
        modules.append("mod " + name + " {\n" + extracted + "\n" + tests + "\n}")
    oracle = r'''
#[test]
fn byte_edits_and_fragmented_headers_match_the_parent() {
    let mut observations = 0_u64;
    for marker in [b'*', b'$'] {
        for width in 0..=19 {
            for offset in [0, 7] {
                let mut wire = vec![b'X'; offset];
                wire.push(marker);
                wire.extend(std::iter::repeat_n(b'9', width));
                wire.extend_from_slice(b"\r\n$4\r\nnext\r\n");
                for edit in offset..wire.len() {
                    let saved = wire[edit];
                    for byte in 0..=255_u8 {
                        wire[edit] = byte;
                        for end in 0..=wire.len() {
                            assert_eq!(parent::header(&wire[..end], offset, marker),
                                       candidate::header(&wire[..end], offset, marker),
                                       "width={width}, offset={offset}, edit={edit}, byte={byte}, end={end}");
                            observations += 1;
                        }
                    }
                    wire[edit] = saved;
                }
            }
        }
    }
    eprintln!("differential_observations={observations}");
}
#[test]
fn mixed_numeric_and_binary_headers_match_the_parent() {
    let mut state = 0x51c0_0015_8000_2026_u64;
    let mut byte = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state as u8
    };
    for case in 0..100_000 {
        let offset = usize::from(byte() % 9);
        let width = usize::from(byte() % 28);
        let marker = if byte() & 1 == 0 {b'*'} else {b'$'};
        let mut wire = vec![b'X'; offset];
        wire.push(marker);
        for _ in 0..width {
            let b = byte();
            wire.push(if b & 3 != 0 {b'0' + b % 10} else {b});
        }
        wire.extend_from_slice(b"\r\n");
        for end in offset..=wire.len() {
            assert_eq!(parent::header(&wire[..end], offset, marker),
                       candidate::header(&wire[..end], offset, marker),
                       "case={case}, offset={offset}, end={end}, wire={wire:?}");
        }
    }
}
'''
    generated = args.output / "header_oracle.rs"
    generated.write_text("\n".join(modules) + oracle)
    binary = args.output / "header-oracle"
    command = [args.rustc, "--test", "--edition=2024", "-C", "opt-level=1", "-C", "debug-assertions=yes", "-C", "overflow-checks=yes", str(generated), "-o", str(binary)]
    built = subprocess.run(command, capture_output=True, text=True)
    (args.output / "build.log").write_text(built.stdout + built.stderr)
    built.check_returncode()
    result = subprocess.run([str(binary), "--nocapture", "--test-threads=1"], capture_output=True, text=True)
    (args.output / "test.log").write_text(result.stdout + result.stderr)
    evidence = dict(
        parent_sha256=hashlib.sha256(parent.encode()).hexdigest(),
        candidate_sha256=hashlib.sha256(candidate.encode()).hexdigest(),
        generated_sha256=hashlib.sha256(generated.read_bytes()).hexdigest(),
        rustc=subprocess.check_output([args.rustc, "-Vv"], text=True),
        command=command, returncode=result.returncode,
        coverage="Exact production header functions; common boundary tests and differential header inputs. Not a service or performance result.",
    )
    (args.output / "evidence.json").write_text(json.dumps(evidence, indent=2) + "\n")
    print(result.stdout + result.stderr)
    result.check_returncode()


if __name__ == "__main__":
    main()
