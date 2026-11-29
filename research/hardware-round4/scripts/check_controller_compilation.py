#!/usr/bin/env python3
"""Compile/check the complete normalized #26 local request transducer.

No timing. No runtime harness modifications. Tables are built in memory and
bound by hashes; this receipt does not claim compiled Rust benchmark execution.
"""
import argparse
import ast
import hashlib
import itertools
import json
import math
import struct
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "harness/src/layouts/family.rs"
raw = SOURCE.read_text().split("= [", 1)[1].rsplit("];", 1)[0]
FAMILY = [tuple(row) for row in ast.literal_eval("[" + raw + "]")]
FAMILY_SET = set(FAMILY)
FIBERS = Counter(tuple(sorted(k for k in state if k >= 0)) for state in FAMILY)
assert len(FIBERS) == 49 and max(FIBERS.values()) == 2
INSERT, DELETE, REPLACE, FULL, MISS, BAD = range(1, 7)


def normalize(row):
    used = sorted({x // 2 for x in row if x >= 0})
    return tuple(-1 if x < 0 else 2 * used.index(x // 2) + (x & 1) for x in row)


def visible_index(row):
    used = sorted({x // 2 for x in row if x >= 0})
    return sum((0 if x < 0 else 1 + used.index(x // 2)) * 5**i
               for i, x in enumerate(row))


def word(kind, slot=0, moves=()):
    assert 0 <= slot < 4 and len(moves) <= 2
    value = kind | len(moves) << 3 | slot << 5
    for j, (src, dst) in enumerate(moves):
        assert 0 <= src < 4 and 0 <= dst < 4 and src != dst
        value |= (src << 2 | dst) << (7 + 4*j)
    assert value < 1 << 15
    return value


def unpack(value):
    kind, count, slot = value & 7, (value >> 3) & 3, (value >> 5) & 3
    moves = tuple(((value >> (9+4*j)) & 3, (value >> (7+4*j)) & 3)
                  for j in range(count))
    return kind, slot, moves


def execute(before, key, command):
    """Slot interpreter carries opaque object identity; no payload decoding."""
    cells = [None if k < 0 else (k // 2, object()) for k in before]
    original = {k: cells[i][1] for i, k in enumerate(before) if k >= 0}
    incoming = object()
    expected = dict(original)
    kind, slot, moves = unpack(command)
    if kind == DELETE:
        assert before[slot] == key
        returned = cells[slot][1]
        cells[slot] = None
        assert returned is expected.pop(key)
    elif kind == REPLACE:
        assert before[slot] == key and not moves
        returned = cells[slot][1]
        cells[slot] = (key // 2, incoming)
        assert returned is expected[key]
        expected[key] = incoming
    elif kind == INSERT:
        assert key not in original
        expected[key] = incoming
    else:
        assert kind in (FULL, MISS) and not moves
        assert key not in original
    moved = set()
    for src, dst in moves:
        assert cells[src] is not None and cells[dst] is None
        assert cells[src][1] not in moved
        moved.add(cells[src][1])
        cells[dst], cells[src] = cells[src], None
    if kind == INSERT:
        assert cells[slot] is None
        cells[slot] = (key // 2, incoming)
    visible = tuple(-1 if c is None else 2*c[0] for c in cells)
    state_id = DECODER[visible_index(visible)]
    assert state_id != 255
    homes = FAMILY[state_id]
    decoded = {2*c[0] + (homes[i] & 1): c[1]
               for i, c in enumerate(cells) if c is not None}
    assert decoded.keys() == expected.keys()
    assert all(decoded[k] is expected[k] for k in expected)
    return tuple(-1 if c is None else 2*c[0] + (homes[i] & 1)
                 for i, c in enumerate(cells))


def candidates(before, kind, key):
    old = {x for x in before if x >= 0}
    desired = old | {key} if kind == INSERT else old - {key}
    surviving = old & desired
    result = []
    for after in set(itertools.permutations(tuple(sorted(desired)) + (-1,)*(4-len(desired)))):
        if normalize(after) not in FAMILY_SET:
            continue
        pending = [(before.index(k), after.index(k)) for k in surviving
                   if before.index(k) != after.index(k)]
        if len(pending) > 2:
            continue
        current = list(before)
        slot = after.index(key) if kind == INSERT else before.index(key)
        if kind == DELETE:
            current[slot] = -1
        moves = []
        while pending:
            available = [(a,b) for a,b in pending if current[b] == -1]
            if not available:
                break
            src,dst = min(available, key=lambda pair:(pair[1],pair[0]))
            current[dst],current[src] = current[src],-1
            pending.remove((src,dst))
            moves.append((src,dst))
        if pending:
            continue
        if kind == INSERT:
            assert current[slot] == -1
            current[slot] = key
        assert tuple(current) == after
        result.append((after,word(kind,slot,moves)))
    assert result
    return sorted(result)


def bfs_endpoints(before,kind,key):
    """Independent source-to-hole exploration; no endpoint permutation filter."""
    row = list(before)
    if kind == DELETE:
        row[row.index(key)] = -1
    frontier = {(tuple(row),frozenset())}
    accepted = {}
    for depth in range(3):
        next_frontier = set()
        for current,moved in frontier:
            endpoints = []
            if kind == INSERT:
                for hole,k in enumerate(current):
                    if k == -1:
                        target = list(current)
                        target[hole] = key
                        endpoints.append(tuple(target))
            else:
                endpoints.append(current)
            for target in endpoints:
                if normalize(target) in FAMILY_SET:
                    accepted[target] = min(accepted.get(target,3),depth)
            if depth == 2:
                continue
            for src,k in enumerate(current):
                if k < 0 or k in moved:
                    continue
                for dst,v in enumerate(current):
                    if v < 0:
                        successor = list(current)
                        successor[dst],successor[src] = successor[src],-1
                        next_frontier.add((tuple(successor),moved | {k}))
        frontier = next_frontier
    return accepted


def insertion_symbols(state, relation, home):
    if relation & 1:
        return state, 2*(relation//2)+home
    gap = relation//2
    # Symbol relabeling only. Runtime implementation compares u64s and never
    # adds one to an actual numeric key, including u64::MAX.
    before = tuple(x if x < 0 or x//2 < gap else x+2 for x in state)
    return before, 2*gap+home


def classify(before,key):
    residues = sorted({x//2 for x in before if x >= 0})
    q,home = key//2,key&1
    below = sum(r < q for r in residues)
    relation = 2*below + int(q in residues)
    return 2*relation+home


def footprint(command,stride,offset,line=64):
    _,slot,moves = unpack(command)
    touched = {slot} | {i for pair in moves for i in pair}
    return frozenset(j for i in touched
                     for j in range((offset+i*stride)//line,
                                    (offset+(i+1)*stride-1)//line+1))


DECODER = [255]*625
for state_id,state in enumerate(FAMILY):
    index = visible_index(state)
    assert DECODER[index] == 255
    DECODER[index] = state_id
PACKED_STATES = [sum((8 if k < 0 else k) << (4*i) for i,k in enumerate(state))
                 for state in FAMILY]
ROUTE = [0x8000 | word(BAD)] * (79*22)
REQUESTS = []
controls = Counter()
for state_id,state in enumerate(FAMILY):
    n = sum(k >= 0 for k in state)
    r = len({k//2 for k in state if k >= 0})
    for relation in range(2*r+1):
        for home in range(2):
            before,key = insertion_symbols(state,relation,home)
            letter = 2*relation+home
            assert classify(before,key) == letter
            if key in before:
                command = word(REPLACE,before.index(key))
                ROUTE[22*state_id+letter] = 0x8000 | command
                controls['replace'] += 1
                execute(before,key,command)
            elif n == 4:
                command = word(FULL)
                ROUTE[22*state_id+letter] = 0x8000 | command
                controls['full'] += 1
                execute(before,key,command)
            else:
                ROUTE[22*state_id+letter] = len(REQUESTS)
                REQUESTS.append((state_id,letter,before,INSERT,key))
    for slot,key in enumerate(state):
        if key < 0:
            ROUTE[22*state_id+18+slot] = 0x8000 | word(MISS)
            controls['empty_slot'] += 1
            absent = 2*(1+max((k//2 for k in state if k >= 0),default=-1))
            execute(state,absent,word(MISS))
        else:
            ROUTE[22*state_id+18+slot] = len(REQUESTS)
            REQUESTS.append((state_id,18+slot,state,DELETE,key))

CANDIDATES = []
for _,_,before,kind,key in REQUESTS:
    options = candidates(before,kind,key)
    expected = bfs_endpoints(before,kind,key)
    assert {after:len(unpack(command)[2]) for after,command in options} == expected
    for after,command in options:
        assert execute(before,key,command) == after
    CANDIDATES.append(options)

assert all(1 <= len(options) <= 2 for options in CANDIDATES)
PAIRS = [(options[0][1], options[-1][1]) for options in CANDIDATES]


def u16s(values):
    return b''.join(struct.pack('<H',x) for x in values)


def compile_geometry(stride,alignment,line=64):
    phases = list(range(0,line,math.gcd(line,alignment)))
    words = []
    selections = [0]*len(REQUESTS)
    for phase_id,phase in enumerate(phases):
        for request_id,((_,_,before,kind,key),options) in enumerate(zip(REQUESTS,CANDIDATES)):
            after,command = min(options,key=lambda c:(len(footprint(c[1],stride,phase,line)),
                                                     len(unpack(c[1])[2]),c[0]))
            assert execute(before,key,command) == after
            words.append(command)
            if command != PAIRS[request_id][0]:
                assert command == PAIRS[request_id][1]
                selections[request_id] |= 1 << phase_id
    image = bytes(DECODER)+u16s(PACKED_STATES)+u16s(ROUTE)+u16s(words)
    pair_bytes = u16s([w for pair in PAIRS for w in pair])
    selection_bytes = b''.join(mask.to_bytes((len(phases)+7)//8,'little') for mask in selections)
    compact_image = bytes(DECODER)+u16s(PACKED_STATES)+u16s(ROUTE)+pair_bytes+selection_bytes
    for phase_id in range(len(phases)):
        for request_id,pair in enumerate(PAIRS):
            selected = pair[(selections[request_id] >> phase_id) & 1]
            assert selected == words[phase_id*len(REQUESTS)+request_id]
    return dict(stride=stride,alignment=alignment,line=line,alignment_phases=phases,
                request_commands=len(words),policy_bytes=len(words)*2,
                common_tables_bytes=625+158+79*22*2,total_bytes=len(image),
                complete_image_sha256=hashlib.sha256(image).hexdigest(),
                policy_sha256=hashlib.sha256(u16s(words)).hexdigest(),
                paired_action_bytes=len(pair_bytes),selection_mask_bytes=len(selection_bytes),
                paired_common_tables_bytes=625+158+79*22*2+len(pair_bytes),
                paired_total_table_bytes=len(compact_image),
                paired_image_sha256=hashlib.sha256(compact_image).hexdigest(),
                paired_policy_equals_flat_policy=True), words


def verify_concrete_route(words,stride,alignment):
    count=0
    phase_count=64//math.gcd(64,alignment)
    for before in itertools.product(range(-1,8),repeat=4):
        live=[k for k in before if k>=0]
        if len(live)!=len(set(live)) or normalize(before) not in FAMILY_SET:
            continue
        state_id=DECODER[visible_index(before)]
        requests=[(DELETE,k) for k in live]
        if len(live)<4:
            requests += [(INSERT,k) for k in range(8) if k not in live]
        for kind,key in requests:
            letter=18+before.index(key) if kind==DELETE else classify(before,key)
            request_id=ROUTE[22*state_id+letter]
            assert request_id < len(REQUESTS)
            # The exact common-union instance and its normalized symbol request
            # must have identical source plans, not merely equal key sets.
            options=candidates(before,kind,key)
            for phase_id in range(phase_count):
                offset=phase_id*math.gcd(64,alignment)
                expected=min(options,key=lambda c:(len(footprint(c[1],stride,offset)),
                                                   len(unpack(c[1])[2]),c[0]))[1]
                actual=words[phase_id*len(REQUESTS)+request_id]
                assert actual==expected
                execute(before,key,actual)
            count+=1
    return count


def verify_extreme_lifts(words,alignment):
    checked=0
    for request_id,(_,_,before,kind,key) in enumerate(REQUESTS):
        union=sorted({k//2 for k in before if k>=0} | {key//2})
        k=len(union)
        targets={1:[0],2:[0,2**64-1],3:[0,2**63,2**64-1],4:[0,1,2**63,2**64-1]}[k]
        mapping=dict(zip(union,targets))
        lifted=tuple(-1 if x<0 else 2*mapping[x//2]+(x&1) for x in before)
        lifted_key=2*mapping[key//2]+(key&1)
        for phase_id in range(64//math.gcd(64,alignment)):
            command=words[phase_id*len(REQUESTS)+request_id]
            execute(lifted,lifted_key,command)
            checked+=1
    return checked


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--output',type=Path,default=ROOT/'results/controller-compilation.json')
    parser.add_argument('--emit-rust',type=Path)
    args=parser.parse_args()
    reports=[]
    geometry_words=[]
    for stride in [32,40,88,280]:
        report,words=compile_geometry(stride,8)
        report['concrete_changing_requests_cross_checked']=verify_concrete_route(words,stride,8)
        report['u64_extreme_lift_checks']=verify_extreme_lifts(words,8)
        reports.append(report)
        geometry_words.append((stride,words))
    hist=Counter(len(x) for x in CANDIDATES)
    report=dict(family_sha256=hashlib.sha256(SOURCE.read_bytes()).hexdigest(),
        checker_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        states=len(FAMILY),decoder_bytes=625,packed_state_bytes=158,
        normalized_logical_keysets=len(FIBERS),
        representation_fiber_multiplicities=dict(sorted(Counter(FIBERS.values()).items())),
        route_entries=len(ROUTE),route_bytes=2*len(ROUTE),
        normalized_changing_requests=len(REQUESTS),
        normalized_insertions=sum(x[3]==INSERT for x in REQUESTS),
        normalized_deletions=sum(x[3]==DELETE for x in REQUESTS),
        normalized_safe_successors=sum(len(x) for x in CANDIDATES),
        successor_multiplicity_histogram=dict(sorted(hist.items())),
        controls=dict(controls),command_bits=15,command_storage_bytes=2,
        unique_command_words=len({word for options in CANDIDATES for _,word in options}),
        geometries=reports,
        scope='Complete finite quotient/controller compilation and stored opaque identity checks; no benchmark or Rust interpreter execution; future Rust API must return rejected incoming V unchanged. Full-cell equal-weight address-line objective only; geometry fixtures are not runtime measurements.')
    if args.emit_rust:
        def array(name,kind,values):
            rows=[', '.join(str(x) for x in values[i:i+16])+',' for i in range(0,len(values),16)]
            return f'#[rustfmt::skip]\npub(super) static {name}: [{kind}; {len(values)}] = [\n'+''.join('    '+row+'\n' for row in rows)+'];\n'
        rust=("// Generated by scripts/check_controller_compilation.py; do not hand-edit.\n"
              f"// Family SHA-256: {report['family_sha256']}\n"
              f"// Generator SHA-256: {report['checker_sha256']}\n"
              "// Phase masks bind to line=64, cell alignment=8 and the named actual stride.\n")
        rust+=array('STATE_ID','u8',DECODER)
        rust+=array('ROUTE','u16',ROUTE)
        rust+=array('ACTION_PAIRS','u32',[a|(b<<16) for a,b in PAIRS])
        for stride,words in geometry_words:
            masks=[]
            for request_id,pair in enumerate(PAIRS):
                mask=0
                for phase in range(8):
                    value=words[phase*len(PAIRS)+request_id]
                    if value!=pair[0]:
                        assert value==pair[1]
                        mask|=1<<phase
                masks.append(mask)
            rust+=array(f'PHASE_{stride}','u8',masks)
        rust+='pub(super) const COMMON_ARRAY_BYTES: usize = 625 + 3476 + 2144;\n'
        rust+='pub(super) const GEOMETRY_ARRAY_BYTES: usize = 536;\n'
        rust+='pub(super) const ALL_ARRAY_BYTES: usize = COMMON_ARRAY_BYTES + 4 * GEOMETRY_ARRAY_BYTES;\n'
        args.emit_rust.parent.mkdir(parents=True,exist_ok=True)
        args.emit_rust.write_text(rust)
        report['generated_rust_sha256']=hashlib.sha256(rust.encode()).hexdigest()
        report['generated_rust_array_bytes']={
            'common_without_query_decoder':6245,
            'one_geometry_phase_mask':536,
            'all_four_geometries_without_query_decoder':8389,
            'retained_legacy_direct_query_decoder':625,
            'active_geometry_plus_legacy_query_decoder':7406}
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps(report,indent=2))


if __name__=='__main__':
    main()
