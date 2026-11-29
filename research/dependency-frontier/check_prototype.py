"""Independent finite DAG oracle for the Rust #29 representation.

No candidate Python modules imported. Exhaustive finite statements only.
Usage: python3 check_prototype.py --binary PATH --max-n 8 --out PATH
Initial per-run wall budget is 60 seconds (external timeout recommended).
"""
import argparse
import hashlib
import json
import subprocess
from pathlib import Path


def ideals(rows):
    for mask in range(1 << len(rows)):
        if all(not(mask >> i & 1) or rows[i] & ~mask == 0
               for i in range(len(rows))):
            yield mask


def predecessors(rows):
    for pred in ideals(rows):
        unrelated = [i for i in range(len(rows)) if not(pred >> i & 1)]
        # The only new possible three-antichain must contain the new event.
        if any(not(rows[b] >> a & 1)
               for j, a in enumerate(unrelated) for b in unrelated[j + 1:]):
            continue
        nonmaximal = 0
        for i in range(len(rows)):
            if pred >> i & 1:
                nonmaximal |= rows[i]
        yield pred, pred & ~nonmaximal


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', required=True)
    parser.add_argument('--max-n', type=int, default=8)
    parser.add_argument('--out', required=True)
    args = parser.parse_args()
    assert 1 <= args.max_n <= 8
    binary = Path(args.binary).resolve()
    proc = subprocess.Popen([str(binary)], stdin=subprocess.PIPE,
                            stdout=subprocess.PIPE, text=True, bufsize=1)
    counts = [0] * (args.max_n + 1)
    stages = relation_queries = compositions = represented_ideals = 0
    max_nodes = max_height = max_recourse = max_visits = max_parents = 0
    witness = None

    def run(parents):
        proc.stdin.write(' '.join(map(str, parents)) + '\n')
        proc.stdin.flush()
        line = proc.stdout.readline()
        assert line, 'Rust process stopped'
        return json.loads(line)

    def visit(rows, parents):
        nonlocal stages, relation_queries, compositions, represented_ideals
        nonlocal max_nodes, max_height, max_recourse, max_visits, max_parents, witness
        if rows:
            out = run(parents)
            assert 'error' not in out, (rows, out)
            n = len(rows)
            counts[n] += 1
            stages += n
            expected = [mask | (1 << i) for i, mask in enumerate(rows)]
            assert out['closures'] == expected, (rows, out)
            relation_queries += n * n
            assert out['nodes'] == sum(out['new_nodes'])
            assert max(out['new_nodes']) <= 8
            max_nodes = max(max_nodes, *out['new_nodes'])
            max_height = max(max_height, out['height'])
            max_visits = max(max_visits, *(c[2] for c in out['costs']))
            max_parents = max(max_parents, *(p.bit_count() for p in parents))
            if max(out['recourse']) > max_recourse:
                max_recourse = max(out['recourse'])
                witness = {'parents': parents, 'colors': out['colors'],
                           'recourse': out['recourse'], 'new_nodes': out['new_nodes']}
            for k, roots in enumerate(out['snapshots'], 1):
                a, b = roots
                assert a & b == 0 and a | b == (1 << k) - 1
                assert out['colors'][k-1] == b
                for chain in roots:
                    ids = [i for i in range(k) if chain >> i & 1]
                    assert all(rows[v] >> u & 1
                               for j, u in enumerate(ids) for v in ids[j+1:])
                # Every exact ideal has two cuts in the retained old roots.
                for ideal in ideals(rows[:k]):
                    decoded = 0
                    for chain in roots:
                        selected = ideal & chain
                        cut = selected.bit_length()
                        decoded |= chain & ((1 << cut) - 1)
                    assert decoded == ideal
                    represented_ideals += 1
            assert out['joins'] == [a | b for a in expected for b in expected]
            assert out['meets'] == [a & b for a in expected for b in expected]
            compositions += 2 * n * n
        if len(rows) < args.max_n:
            for pred, maximal in predecessors(rows):
                visit(rows + [pred], parents + [maximal])

    try:
        visit([], [])
        # Repeated/redundant graph edges do not change an ideal's semantics.
        maximal = [0, 0, 3, 1, 12]
        redundant = [0, 0, 3, 1, 15]
        one, two = run(maximal), run(redundant)
        assert one['closures'] == two['closures']
        # Invalid arrival after a sealed component remains width-three.
        negative = run([0, 0, 3, 4, 4, 4])
        assert negative.get('error') == 'width exceeds two'
    finally:
        proc.stdin.close()
        assert proc.wait(timeout=5) == 0
    root = Path(__file__).resolve().parent
    receipt = {
        'status': 'all assertions passed', 'evidence': 'independent finite Rust/oracle comparison',
        'max_n': args.max_n, 'posets_by_size': counts, 'traces': sum(counts),
        'insertions_replayed': stages, 'principal_membership_answers': relation_queries,
        'old_snapshot_ideal_decodes': represented_ideals,
        'cross_version_union_intersection_cases': compositions,
        'maximum_new_nodes_per_insert': max_nodes, 'maximum_height': max_height,
        'maximum_logical_recourse': max_recourse, 'maximum_insert_node_visits': max_visits,
        'maximum_minimal_parent_count': max_parents,
        'logical_recourse_witness': witness,
        'negative_controls': ['width three after sealed prefix', 'redundant parent equivalence'],
        'source_sha256': {name: hashlib.sha256((root / name).read_bytes()).hexdigest()
                          for name in ('frontier.rs', 'check_prototype.py')},
        'binary_sha256': hashlib.sha256(binary.read_bytes()).hexdigest(),
        'performance_claim': False,
    }
    Path(args.out).write_text(json.dumps(receipt, indent=2) + '\n')
    print(json.dumps(receipt, indent=2))


if __name__ == '__main__':
    main()
