#!/usr/bin/env python3
"""Prepare a separate layout-only copy; never modify the frozen allocation probe."""
from __future__ import annotations
import argparse
import difflib
import hashlib
import json
from pathlib import Path
import shutil


def hash_bytes(data):
    return hashlib.sha256(data).hexdigest()


def section(source, start, end):
    begin = source.index(start)
    return source[begin:source.index(end, begin)]


def prepare(study, source, output, variant):
    if output.exists():
        raise ValueError('Refusing to overwrite a layout preparation')
    output.mkdir(parents=True)
    source_codec = (source / 'resp_codec.rs').read_text()
    original = source_codec
    input_needle = '        let encoded = encode(args.into_iter(), &mut encoder)?;'
    assert source_codec.count(input_needle) == 1
    source_codec = source_codec.replace(input_needle, '        research_input(&args);\n' + input_needle)
    if variant == 'shrunk':
        needle = '            spans.shrink_to_fit();'
        assert source_codec.count(needle) == 1
        source_codec = source_codec.replace(needle, '            research_collected(&spans);\n' + needle)
    elif variant == 'unshrunk':
        needle = '''            args.map(|arg| {
                let span = encoder.request_argument(&without_attributes(arg))?;
                Ok((span.start, span.end))
            })
            .collect::<Result<Vec<_>, CodecError>>()'''
        replacement = '''            let spans = args.map(|arg| {
                let span = encoder.request_argument(&without_attributes(arg))?;
                Ok((span.start, span.end))
            })
            .collect::<Result<Vec<_>, CodecError>>()?;
            research_collected(&spans);
            Ok(spans)'''
        assert source_codec.count(needle) == 1
        source_codec = source_codec.replace(needle, replacement)
    else:
        raise ValueError(variant)
    source_codec += '\n' + (study / 'layout_extension.rs').read_text()
    (output / 'resp_codec.rs').write_text(source_codec)
    for rel in ['limits.rs', 'resp/inline.rs', 'resp/quoted.rs', 'reference_codec.rs']:
        destination = output / rel
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source / rel, destination)
    original_resp = (source / 'resp.rs').read_text()
    resp = original_resp + '\nimpl Decoder { pub(crate) fn research_spans_capacity(&self) -> usize { self.spans.capacity() } }\n'
    (output / 'resp.rs').write_text(resp)
    probe = (source / 'mechanism_probe.rs').read_text()
    sections = {
        'meaning_and_drive': section(probe, 'fn hash_bytes(', '#[derive(Clone, Copy)]\nstruct Record'),
        'case_geometry': section(probe, '#[derive(Clone, Copy)]\nenum Shape', 'fn print_counts('),
        'case_list': section(probe, '    let cases = [', '    for case in cases {'),
    }
    tail = (study / 'layout_tail.rs').read_text().replace('    // CASES_FROM_FROZEN_PROBE\n', sections['case_list'])
    header = '// Separate instrumented layout diagnostic. No counting allocator.\nconst RETAIN_BUFFER: usize = 2 * 1024 * 1024;\nmod limits;\nmod resp;\nmod resp_codec;\nmod reference_codec;\n'
    (output / 'layout_probe.rs').write_text(header + sections['meaning_and_drive'] + sections['case_geometry'] + tail)
    changes = ''.join(difflib.unified_diff(original.splitlines(True), source_codec.splitlines(True), fromfile='exact-variant/resp_codec.rs', tofile='layout-only/resp_codec.rs'))
    changes += ''.join(difflib.unified_diff(original_resp.splitlines(True), resp.splitlines(True), fromfile='exact-common/resp.rs', tofile='layout-only/resp.rs'))
    (output / 'instrumentation.diff').write_text(changes)
    record = {'schema': 'resp3-layout-preparation-v1', 'variant': variant, 'instrumented_diagnostic_only': True, 'allocation_probe_modified': False, 'source_codec_sha256': hash_bytes(original.encode()), 'instrumented_codec_sha256': hash_bytes(source_codec.encode()), 'frozen_probe_sha256': hash_bytes(probe.encode()), 'geometry_sections': {name: {'bytes': len(text.encode()), 'sha256': hash_bytes(text.encode())} for name, text in sections.items()}, 'complete_source_differences': 'instrumentation.diff', 'compiled': False, 'executed': False}
    (output / 'layout-manifest.json').write_text(json.dumps(record, indent=2) + '\n')
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--variant', choices=['unshrunk', 'shrunk'], required=True)
    args = parser.parse_args()
    print(json.dumps(prepare(Path(__file__).resolve().parent, args.source, args.output, args.variant)))


if __name__ == '__main__':
    main()
