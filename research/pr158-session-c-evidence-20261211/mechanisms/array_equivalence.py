#!/usr/bin/env python3
"""Prepare matched array-send oracles; compile/run only with --run.

This extracts each arm's actual production send_large_array. Both arms receive
the same candidate test functions and a snapshot of the parent's production
RESP encoder/limits. The separate single-thread allocation probe is mechanism
evidence only: it is neither a real TCP measurement nor whole-server acceptance.

Use an externally coordinated heavy-resource lock before invoking --run.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import shlex
import subprocess
import textwrap
from pathlib import Path


ROOT = Path('/workspace/scratch/8dd9d871cc6a')
EXPECTED_HEAD = '3207c15d75d926846fde6d3e368d4de81a4dca3d'
SERVICE = Path('crates/nazo-state-server/src')


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def git(directory: Path, *args: str) -> str:
    return subprocess.check_output(['git', '-C', str(directory), *args], text=True).strip()


def function(source: str, name: str) -> str:
    """Extract a rustfmt-shaped function, preserving its literal source bytes.

    The selected functions contain no multiline literals ending at the function
    indentation. Requiring a unique declaration and same-indent closing brace
    deliberately fails rather than guessing after a future source rewrite.
    """
    declarations = list(re.finditer(
        rf'(?m)^(?P<indent>[ \t]*)fn {re.escape(name)}\b', source))
    if len(declarations) != 1:
        raise ValueError(f'expected one function {name}, found {len(declarations)}')
    declaration = declarations[0]
    end = re.search(rf'(?m)^{re.escape(declaration["indent"])}\}}[ \t]*$',
                    source[declaration.end():])
    if end is None:
        raise ValueError(f'no function boundary for {name}')
    result = source[declaration.start():declaration.end() + end.end()]
    return textwrap.dedent(result) + '\n'


PROBE = r'''
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct AllocationCounter;
static ENABLED: AtomicBool = AtomicBool::new(false);
static ALLOC: AtomicUsize = AtomicUsize::new(0);
static ZEROED: AtomicUsize = AtomicUsize::new(0);
static REALLOC: AtomicUsize = AtomicUsize::new(0);
static DEALLOC: AtomicUsize = AtomicUsize::new(0);
static REQUESTED: AtomicUsize = AtomicUsize::new(0);
static RELEASED: AtomicUsize = AtomicUsize::new(0);

// This allocator is confined to this separate diagnostic executable. It does
// not alter the server, the linked native library or an embedding application.
unsafe impl GlobalAlloc for AllocationCounter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if ENABLED.load(Ordering::Relaxed) {
            ALLOC.fetch_add(1, Ordering::Relaxed);
            REQUESTED.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if ENABLED.load(Ordering::Relaxed) {
            ZEROED.fetch_add(1, Ordering::Relaxed);
            REQUESTED.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if ENABLED.load(Ordering::Relaxed) {
            REALLOC.fetch_add(1, Ordering::Relaxed);
            REQUESTED.fetch_add(new_size, Ordering::Relaxed);
            RELEASED.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ENABLED.load(Ordering::Relaxed) {
            DEALLOC.fetch_add(1, Ordering::Relaxed);
            RELEASED.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: AllocationCounter = AllocationCounter;

#[derive(Default)]
struct FullSink {
    calls: usize,
    bytes: usize,
    pieces: usize,
    checksum: u64,
}
impl Write for FullSink {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> { unreachable!() }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
    fn write_vectored(&mut self, slices: &[io::IoSlice<'_>]) -> io::Result<usize> {
        // Keep construction and access observable without allocating or copying
        // the response payload into another buffer inside the measured window.
        let slices = std::hint::black_box(slices);
        let mut bytes = 0;
        for slice in slices {
            bytes += slice.len();
            if let (Some(first), Some(last)) = (slice.first(), slice.last()) {
                self.checksum = self.checksum.wrapping_add(u64::from(*first) + u64::from(*last));
            }
        }
        self.calls += 1;
        self.bytes += bytes;
        self.pieces += slices.len();
        Ok(bytes)
    }
}

fn main() {
    use std::mem::size_of;
    println!(
        "{{\"kind\":\"layout\",\"usize\":{},\"io_slice\":{},\"vec_headers\":{},\"vec_parts\":{},\"inline_headers\":{},\"inline_parts\":{},\"prefix\":24,\"compiler_stack_frame_measured\":false}}",
        size_of::<usize>(), size_of::<io::IoSlice<'_>>(),
        size_of::<Vec<[u8; 24]>>(), size_of::<Vec<io::IoSlice<'_>>>(),
        size_of::<smallvec::SmallVec<[[u8; 24]; 8]>>(),
        size_of::<smallvec::SmallVec<[io::IoSlice<'_>; 25]>>(),
    );
    static VALUE: [u8; 32 * 1024] = [0xa5; 32 * 1024];
    for n in [1, 4, 8, 9, 16, 32, 256] {
        let values = vec![Some(VALUE.as_slice()); n];
        for version in [resp_codec::RespVersion::Resp2, resp_codec::RespVersion::Resp3] {
            let size = resp::array_size_version(&values, version).unwrap();
            for repetition in 0..3 {
                let mut sink = FullSink::default();
                let mut pending = Vec::new();
                for count in [&ALLOC, &ZEROED, &REALLOC, &DEALLOC, &REQUESTED, &RELEASED] {
                    count.store(0, Ordering::Relaxed);
                }
                ENABLED.store(true, Ordering::SeqCst);
                let result = send_large_array(
                    std::hint::black_box(&mut sink),
                    std::hint::black_box(&mut pending),
                    std::hint::black_box(values.as_slice()),
                    std::hint::black_box(size), version,
                );
                ENABLED.store(false, Ordering::SeqCst);
                let counts = [&ALLOC, &ZEROED, &REALLOC, &DEALLOC, &REQUESTED, &RELEASED]
                    .map(|counter| counter.load(Ordering::Relaxed));
                result.unwrap();
                assert_eq!(sink.calls, 1);
                assert_eq!(sink.bytes, size);
                assert_eq!(sink.pieces, 1 + 3 * n);
                assert!(pending.is_empty());
                assert_eq!(pending.capacity(), 0);
                println!(
                    "{{\"kind\":\"allocation\",\"n\":{},\"resp\":{},\"repetition\":{},\"alloc\":{},\"alloc_zeroed\":{},\"realloc\":{},\"dealloc\":{},\"requested_bytes\":{},\"released_bytes\":{},\"wire_bytes\":{},\"checksum\":{}}}",
                    n, if version == resp_codec::RespVersion::Resp2 { 2 } else { 3 },
                    repetition, counts[0], counts[1], counts[2], counts[3],
                    counts[4], counts[5], sink.bytes, std::hint::black_box(sink.checksum),
                );
            }
        }
    }
}
'''


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--parent', type=Path, default=ROOT / 'nazo-state-c-parent')
    parser.add_argument('--candidate', type=Path, default=ROOT / 'nazo-state-c-array')
    parser.add_argument('--artifacts', type=Path, default=ROOT / 'builds/parent-ci/native.jsonl')
    parser.add_argument('--build-manifest', type=Path,
                        default=ROOT / 'builds/parent-ci/manifest.incomplete.json')
    parser.add_argument('--out', type=Path, default=ROOT / 'array-equivalence')
    parser.add_argument('--rustc', type=Path)
    parser.add_argument('--run', action='store_true', help='compile and run; otherwise generate only')
    args = parser.parse_args()
    args.out = args.out.resolve()
    args.out.mkdir(parents=True, exist_ok=False)
    build_manifest = json.loads(args.build_manifest.read_text())
    rustc = str(args.rustc or build_manifest['environment']['RUSTC'])
    artifacts = [json.loads(line) for line in args.artifacts.read_text().splitlines() if line.strip()]
    if not any(row.get('reason') == 'build-finished' and row.get('success') for row in artifacts):
        raise ValueError('native artifact log has no successful build-finished record')
    def artifact_libraries(row):
        # Cargo may rewrite its public target/release/libname.rlib alias when
        # another feature union is built. The hash-matched metadata sibling
        # identifies this artifact and remains independent of that alias.
        hashed = {Path(name).with_suffix('.rlib') for name in row.get('filenames', [])
                  if name.endswith('.rmeta') and Path(name).with_suffix('.rlib').is_file()}
        return hashed or {Path(name) for name in row.get('filenames', [])
                          if name.endswith('.rlib')}

    all_libraries = sorted({path for row in artifacts for path in artifact_libraries(row)})
    if not all_libraries or any(not path.is_file() for path in all_libraries):
        raise ValueError('one or more recorded native dependency libraries are missing')
    externs = {}
    dependency_records = {}
    for name in ('nazo_state', 'smallvec'):
        rows = [row for row in artifacts if row.get('reason') == 'compiler-artifact'
                and row.get('target', {}).get('name') == name]
        files = {path for row in rows for path in artifact_libraries(row)}
        if len(files) != 1:
            raise ValueError(f'expected one recorded {name} rlib, found {files}')
        externs[name] = files.pop()
        dependency_records[name] = rows
    shared_files = ['resp.rs', 'resp/inline.rs', 'resp/quoted.rs', 'limits.rs']
    source_inputs = {}
    for relative in shared_files:
        path = args.parent / SERVICE / relative
        data = path.read_bytes()
        target = args.out / 'shared' / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        if relative.startswith('resp/'):
            # An explicit #[path] module resolves its child files alongside
            # that path. Preserve the exact child bytes at that lookup path.
            (args.out / 'shared' / Path(relative).name).write_bytes(data)
        source_inputs[str(path)] = digest(data)
    codec_path = args.parent / SERVICE / 'resp_codec.rs'
    codec = codec_path.read_text()
    source_inputs[str(codec_path)] = digest(codec_path.read_bytes())
    version = re.search(r'(?ms)^#\[derive[^\n]+\]\npub enum RespVersion \{.*?^\}', codec)
    if not version:
        raise ValueError('cannot extract the exact production RespVersion enum')
    sources = {}
    for role, directory in [('parent', args.parent), ('candidate', args.candidate)]:
        if git(directory, 'rev-parse', 'HEAD') != EXPECTED_HEAD:
            raise ValueError(f'{role} is no longer based on the frozen head')
        if role == 'parent' and git(directory, 'status', '--porcelain'):
            raise ValueError('parent working tree is not clean')
        path = directory / SERVICE / 'lib.rs'
        data = path.read_bytes()
        source_inputs[str(path)] = digest(data)
        sources[role] = data.decode()
    retain = re.search(r'(?m)^const RETAIN_BUFFER:[^\n]+;', sources['parent'])
    if not retain:
        raise ValueError('missing production RETAIN_BUFFER constant')
    tests = '\n'.join([
        function(sources['candidate'], 'check_partial_array_writes'),
        '#[test]\n' + function(sources['candidate'], 'partial_array_writes_own_exactly_the_unsent_frame'),
        '#[test]\n' + function(sources['candidate'],
                             'partial_array_writes_preserve_protocols_across_inline_directory_limit'),
    ])
    common = ('#![allow(dead_code)]\nuse std::io::{self, Write};\n'
              '#[path = "shared/limits.rs"] mod limits;\n'
              '#[path = "shared/resp.rs"] mod resp;\n'
              f'mod resp_codec {{\n{version.group()}\n}}\n{retain.group()}\n')
    arguments = [rustc, '--edition=2024', '-C', 'opt-level=3', '-C', 'lto=off',
                 '-C', 'codegen-units=1', '-C', 'debuginfo=0']
    for name, path in externs.items():
        arguments += ['--extern', f'{name}={path}']
    dependency_directories = {Path(name).parent for row in artifacts
                              for name in row.get('filenames', [])}
    dependency_directories.update(path.parent for path in all_libraries)
    for directory in sorted(dependency_directories):
        arguments += ['-L', f'dependency={directory}']
    commands = []
    generated = {}
    for role in ('parent', 'candidate'):
        production = function(sources[role], 'send_large_array')
        for kind, tail in [('tests', f'#[cfg(test)] mod array_oracles {{\nuse super::*;\n{tests}\n}}\n'),
                           ('probe', PROBE)]:
            source = args.out / f'{role}_{kind}.rs'
            source.write_text(common + production + tail)
            generated[source.name] = digest(source.read_bytes())
            binary = args.out / f'{role}-{kind}'
            command = [*arguments, '--crate-name', f'array_{role}_{kind}', str(source), '-o', str(binary)]
            if kind == 'tests':
                command += ['--test', '-C', 'debug-assertions=yes', '-C', 'overflow-checks=yes']
                run = [str(binary), 'array_oracles::partial_array_writes', '--test-threads=1', '--nocapture']
            else:
                command += ['-C', 'debug-assertions=no', '-C', 'overflow-checks=no']
                run = [str(binary)]
            commands.append({'role': role, 'kind': kind, 'compile': command, 'run': run})
    library_hashes = {str(path): digest(path.read_bytes()) for path in all_libraries}
    manifest = {
        'scope': 'extracted-function correctness and allocation mechanism; not TCP performance',
        'frozen_head': EXPECTED_HEAD, 'source_inputs_sha256': source_inputs,
        'shared_tests_sha256': digest(tests.encode()), 'generated_sha256': generated,
        'artifact_log': str(args.artifacts), 'artifact_log_sha256': digest(args.artifacts.read_bytes()),
        'dependency_records': dependency_records, 'rlib_sha256': library_hashes,
        'commands': commands, 'ran': False,
    }
    manifest_path = args.out / 'manifest.json'
    manifest_path.write_text(json.dumps(manifest, indent=2) + '\n')
    (args.out / 'commands.txt').write_text('\n'.join(
        shlex.join(command[key]) for command in commands for key in ('compile', 'run')) + '\n')
    print(f'Prepared {manifest_path}; compilation requested: {args.run}', flush=True)
    if not args.run:
        return
    manifest['actual_rustc'] = subprocess.check_output([rustc, '-vV'], text=True)
    results = []
    try:
        for command in commands:
            stem = f'{command["role"]}-{command["kind"]}'
            with (args.out / f'{stem}.build.log').open('w') as log:
                subprocess.run(command['compile'], stdout=log, stderr=subprocess.STDOUT, check=True)
            with (args.out / f'{stem}.run.log').open('w') as log:
                subprocess.run(command['run'], stdout=log, stderr=subprocess.STDOUT, check=True)
            output = (args.out / f'{stem}.run.log').read_text()
            if command['kind'] == 'tests':
                if not re.search(r'test result: ok\. 2 passed; 0 failed; 0 ignored;', output):
                    raise ValueError(f'{stem} did not report the two required passing tests')
                results.append({'role': command['role'], 'kind': 'correctness', 'passed': 2})
            else:
                rows = [json.loads(line) for line in output.splitlines() if line.strip()]
                if sum(row.get('kind') == 'allocation' for row in rows) != 42:
                    raise ValueError(f'{stem} lacks one or more allocation windows')
                for row in rows:
                    row['role'] = command['role']
                    results.append(row)
        for path, expected in library_hashes.items():
            if digest(Path(path).read_bytes()) != expected:
                raise ValueError(f'dependency changed during oracle execution: {path}')
        manifest['ran'] = True
    finally:
        manifest['results'] = results
        manifest_path.write_text(json.dumps(manifest, indent=2) + '\n')
        (args.out / 'results.jsonl').write_text(''.join(json.dumps(row) + '\n' for row in results))
    print(json.dumps({'manifest': str(manifest_path), 'result_rows': len(results),
                      'mechanism_only': True}), flush=True)


if __name__ == '__main__':
    main()
