"""Bounded ELF evidence for the held put-entry experiment; never a timing gate by itself.

The ELF/GOT reading and selected-symbol method follow the existing Bridge audit.
All addresses, bodies and relocations come from the new, actually built ELF.
"""
import bisect
import difflib
import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess


PUT = '<nazo_state::byte_memory::ByteStore as nazo_state_server::engine::Engine>::put'
SLOW = 'nazo_state_server::memory::put_with_deadline'
SYMBOLS = {
    'memory_put': PUT,
    'deadline_helper': SLOW,
    'database_memory_put': '<nazo_state_server::database::Database<nazo_state::byte_memory::ByteStore> as nazo_state_server::engine::Engine>::put',
    'memory_dispatch': 'nazo_state_server::commands::dispatch::<nazo_state_server::database::Database<nazo_state::byte_memory::ByteStore>>',
    'engine_memory_execute_inner': 'nazo_state_server::engine::execute_inner::<nazo_state_server::database::Database<nazo_state::byte_memory::ByteStore>, nazo_state_server::engine::execute_version<nazo_state_server::database::Database<nazo_state::byte_memory::ByteStore>>::{closure#0}>',
    'embedded_memory_closure': 'nazo_state_server::embedded::dispatch_inner::<nazo_state::byte_memory::ByteStore>::{closure#4}',
    'embedded_request': '<nazo_state_server::embedded::EmbeddedConnection>::request',
    'embedded_command': '<nazo_state_server::embedded::EmbeddedConnection>::command',
    'embedded_execute': '<nazo_state_server::embedded::EmbeddedConnection>::execute',
    'replace_one': '<nazo_state::byte_memory::ByteStore>::replace_one',
    'replace_one_observed': '<nazo_state::byte_memory::ByteStore>::replace_one_observed',
    'replace_one_indexed': '<nazo_state::byte_memory::ByteStore>::replace_one_indexed',
    'tracking_read': 'nazo_state_server::client::tracking::read',
    'tracking_finish': '<nazo_state_server::client::tracking::Read>::finish',
    'probe_start': '<nazo_state_server::diagnostics::Probe>::start',
}
CALLERS = ('database_memory_put', 'memory_dispatch', 'engine_memory_execute_inner')
EMBEDDED = ('embedded_memory_closure', 'embedded_request', 'embedded_command', 'embedded_execute')


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(',', ':')).encode()


class ELF:
    def __init__(self, path):
        self.f = Path(path).open('rb')
        header = self.f.read(64)
        if header[:6] != b'\x7fELF\x02\x01':
            self.f.close()
            raise ValueError('requires ELF64 little endian')
        kind, machine, _, _, phoff, shoff, _, _, phsize, phnum, shsize, shnum, shstr = struct.unpack('<HHIQQQIHHHHHH', header[16:])
        if (kind, machine, phsize, shsize) != (3, 62, 56, 64):
            self.f.close()
            raise ValueError('requires x86_64 Linux PIE ELF, without an alternate architecture fallback')
        self.identity = dict(e_type=kind, e_machine=machine, elf_class=64, endian='little')
        self.loads = []
        for i in range(phnum):
            self.f.seek(phoff + i * phsize)
            p = struct.unpack('<IIQQQQQQ', self.f.read(phsize))
            if p[0] == 1:
                self.loads.append((p[2], p[3], p[5]))
        sections = []
        for i in range(shnum):
            self.f.seek(shoff + i * shsize)
            sections.append(struct.unpack('<IIQQQQIIQQ', self.f.read(shsize)))
        self.f.seek(sections[shstr][4])
        strings = self.f.read(sections[shstr][5])
        named = {strings[s[0]:].split(b'\0', 1)[0].decode(): s for s in sections}
        self.relative, self.external = {}, {}
        ds = named['.dynsym']
        ss = sections[ds[6]]
        self.f.seek(ss[4]); dynstr = self.f.read(ss[5])
        self.f.seek(ds[4]); symbols = self.f.read(ds[5])
        rel = named['.rela.dyn']
        self.f.seek(rel[4]); raw = self.f.read(rel[5])
        for offset, info, addend in struct.iter_unpack('<QQq', raw):
            relocation, index = info & 0xffffffff, info >> 32
            if relocation == 8:
                self.relative[offset] = addend
            elif index:
                ent = struct.unpack_from('<IBBHQQ', symbols, index * 24)
                self.external[offset] = dynstr[ent[0]:].split(b'\0', 1)[0].decode()

    def at(self, address, size):
        offset, start, _ = next(s for s in self.loads if s[1] <= address and address + size <= s[1] + s[2])
        self.f.seek(offset + address - start)
        return self.f.read(size)

    def close(self):
        self.f.close()


def frame_summary(instructions):
    reservations, unknown, prefix = [], [], []
    in_prefix = True
    for row in instructions:
        text = row['text']
        opcode = text.split()[0]
        if in_prefix and not opcode.startswith(('call', 'j', 'ret')):
            prefix.append(row)
        else:
            in_prefix = False
        if re.search(r'\b(?:sub|add|and|lea)\w*\b.*,%rsp\b', text):
            match = re.search(r'\bsub\s+\$0x([0-9a-f]+),%rsp\b', text)
            if match:
                reservations.append(dict(offset=row['offset'], bytes=int(match[1], 16)))
            elif not re.search(r'\badd\s+\$0x[0-9a-f]+,%rsp\b', text):
                unknown.append(row)
    first = {r['offset'] for r in prefix}
    return dict(max_rsp_reservation=max((r['bytes'] for r in reservations), default=0),
                reservations=reservations, unknown_stack_adjustments=unknown,
                prefix_reservation=sum(r['bytes'] for r in reservations if r['offset'] in first),
                prefix_pushes=sum(r['text'].split()[0].startswith('push') for r in prefix),
                prefix_stack_writes=sum(bool(re.search(r',\s*(?:-?0x[0-9a-f]+|[0-9]+)?\(%r(?:sp|bp)\)', r['text'])) for r in prefix),
                prefix=prefix[:32], prefix_instruction_count=len(prefix))


def inspect(binary, output, remaining):
    output.mkdir(parents=True, exist_ok=False)
    nm = subprocess.run(['nm', '-S', '-n', '-C', '--defined-only', str(binary)], capture_output=True, text=True, timeout=min(180, remaining()), check=True)
    if len(nm.stdout) > 64 * 1024 * 1024:
        raise ValueError('symbol inventory exceeds bounded audit budget')
    by_name, by_address = {}, {}
    for line in nm.stdout.splitlines():
        parts = line.split(maxsplit=3)
        if len(parts) == 4 and parts[2].lower() == 't':
            item = dict(name=parts[3], address=int(parts[0], 16), size=int(parts[1], 16))
            by_name.setdefault(parts[3], []).append(item)
            by_address.setdefault(item['address'], []).append(item)
    starts = sorted(by_address)
    elf = ELF(binary)

    def label(address):
        index = bisect.bisect_right(starts, address) - 1
        if index >= 0:
            item = by_address[starts[index]][0]
            if address < item['address'] + item['size']:
                return item['name'] + (f'+0x{address-item["address"]:x}' if address != item['address'] else '')
        return f'UNRESOLVED:0x{address:x}'

    def got(slot):
        if slot in elf.external:
            return 'extern:' + elf.external[slot]
        if slot in elf.relative:
            return label(elf.relative[slot])
        return 'file-pointer:' + label(struct.unpack('<Q', elf.at(slot, 8))[0])

    selected = {'__elf__': elf.identity}
    try:
        for key, name in SYMBOLS.items():
            found = [s for n, items in by_name.items() if n == name or re.fullmatch(re.escape(name) + r'\.llvm\.[0-9]+', n) for s in items]
            if len(found) != 1 or found[0]['size'] > 262144:
                selected[key] = dict(name=name, unresolved=True, matches=len(found))
                continue
            item = found[0]
            argv = ['objdump', '--disassemble', '--demangle', '--no-show-raw-insn', f'--start-address={item["address"]}', f'--stop-address={item["address"]+item["size"]}', str(binary)]
            result = subprocess.run(argv, capture_output=True, text=True, timeout=min(90, remaining()), check=True)
            if len(result.stdout) > 4 * 1024 * 1024:
                raise ValueError('selected disassembly exceeds bounded audit budget')
            path = output / (key + '.asm')
            path.write_text(result.stdout)
            instructions, normalized, calls = [], [], []
            for line in result.stdout.splitlines():
                match = re.match(r'^\s*([0-9a-f]+):\s+(.+)$', line)
                if not match:
                    continue
                offset, text = int(match[1], 16) - item['address'], match[2]
                instructions.append(dict(offset=offset, text=text))
                opcode, target = text.split()[0], None
                if opcode in ('call', 'jmp'):
                    direct = re.match(r'(?:call|jmp)\s+([0-9a-f]+)\s+<', text)
                    indirect = re.search(r'\*[^#]*\(%rip\)\s*#\s*([0-9a-f]+)', text)
                    target = label(int(direct[1], 16)) if direct else got(int(indirect[1], 16)) if indirect else None
                    if target:
                        calls.append(dict(offset=offset, opcode=opcode, target=target))
                if target:
                    text = opcode + ' TARGET:' + target
                else:
                    text = re.sub(r'\b([0-9a-f]+)\s+<([^\n]+)>', lambda m: 'SYM:' + m[2], text)
                    text = re.sub(r'-?0x[0-9a-f]+\(%rip\)', 'RIPREL', text)
                normalized.append(re.sub(r'\.llvm\.[0-9]+', '.llvm.<identity>', text))
            (output / (key + '.normalized.txt')).write_text('\n'.join(normalized) + '\n')
            selected[key] = dict(**item, unresolved=False, body_sha256=hashlib.sha256(elf.at(item['address'], item['size'])).hexdigest(),
                                 assembly_sha256=sha(path), instruction_count=len(instructions), normalized=normalized,
                                 frame=frame_summary(instructions), calls=calls)
    finally:
        elf.close()
    return selected


def necessary_conditions(roles, policy):
    failures, comparisons = [], {}
    for binary in ('server', 'commands-driver'):
        p, n = roles['baseline'][binary], roles['candidate'][binary]
        callers = CALLERS + (EMBEDDED if binary == 'commands-driver' else ())
        required = ('memory_put', *callers)
        for role, items in [('baseline', p), ('candidate', n)]:
            failures += [f'{role}/{binary}/{key}: missing, empty or ambiguous actual symbol' for key in required if items[key].get('unresolved') or not items[key].get('instruction_count')]
        helper = n['deadline_helper']
        if helper.get('unresolved') or not helper.get('instruction_count'):
            failures.append(binary + ': independent Some helper unresolved')
        entry = n['memory_put']
        if not entry.get('unresolved'):
            if not helper.get('unresolved') and helper['address'] == entry['address']:
                failures.append(binary + ': Some helper aliases the ordinary put entry')
            frame = entry['frame']
            if frame['unknown_stack_adjustments'] or max(frame['max_rsp_reservation'], frame['prefix_reservation']) > policy['maximum_entry_rsp_reservation'] or frame['prefix_pushes'] > policy['maximum_entry_pushes']:
                failures.append(binary + ': None entry has a large or unknown stack adjustment')
            if not any(row['target'].startswith(SLOW) for row in entry['calls']):
                failures.append(binary + ': the entry does not have a resolved separate Some-helper call')
        for key in callers:
            if p[key].get('unresolved') or n[key].get('unresolved'):
                continue
            before, after = p[key]['frame'], n[key]['frame']
            fields = ('max_rsp_reservation', 'prefix_reservation', 'prefix_pushes', 'prefix_stack_writes')
            growth = [field for field in fields if after[field] > before[field]]
            comparisons[binary + '/' + key] = dict(growth=growth, before={k:before[k] for k in fields}, after={k:after[k] for k in fields}, normalized_equal=p[key]['normalized'] == n[key]['normalized'])
            if growth or before['unknown_stack_adjustments'] or after['unknown_stack_adjustments']:
                failures.append(binary + '/' + key + ': caller frame/spill cost grew or is unresolved')
    return dict(necessary_conditions_passed=not failures, failures=failures, caller_comparisons=comparisons,
                sufficient_for_measurement=False, reason='Root must inspect the actual None branch and selected caller bodies. No source-level, prefix-only, or CI-success substitution.')


def dossier(manifests, output, policy, remaining):
    output.mkdir(parents=True, exist_ok=False)
    roles = {role: {kind: inspect(Path(manifest['binaries'][kind]['path']), output / role / kind, remaining)
                    for kind in ('server', 'commands-driver')} for role, manifest in manifests.items()}
    for kind in ('server', 'commands-driver'):
        for key in SYMBOLS:
            p, n = roles['baseline'][kind][key], roles['candidate'][kind][key]
            if not p.get('unresolved') and not n.get('unresolved'):
                diff = ''.join(difflib.unified_diff([x+'\n' for x in p['normalized']], [x+'\n' for x in n['normalized']], fromfile='P/'+key, tofile='N/'+key))
                (output / (kind + '-' + key + '.diff')).write_text(diff)
    result = dict(schema='native-put-entry-machine-v1', gate=necessary_conditions(roles, policy), roles=roles,
                  scope='Actual frozen stock server and Commands-driver ELF bodies. Request uses the identical Commands-driver ELF. Native-only code is not substituted for service evidence.')
    (output / 'dossier.json').write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')
    return result
