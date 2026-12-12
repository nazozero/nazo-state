"""Finite SC boundary model only; never invokes Rust, a product, or a benchmark.

All event orders preserve each actor's program order. The successful controller
scan may advance only when Activity is absent. Repeated unsuccessful scans do
not change state and are omitted. This checks the new dormant-summary cut, not
the full Rust memory model, wake/park implementation, or every Lua phase.
"""
import json
import unittest


READER = ('enter', 'summary', 'check', 'body', 'exit')
CONTROL = ('mark', 'close', 'scan', 'critical', 'release')


def schedules(reader=READER, publisher_a=()):
    def merge(streams, prefix=()):
        if not any(streams.values()):
            yield prefix
        for actor, events in streams.items():
            if events:
                yield from merge({**streams, actor: events[1:]}, prefix + ((actor, events[0]),))
    yield from merge({'r': reader, 'c': CONTROL, 'a': publisher_a})


def evaluate(*, initial_used=False, publish_summary=True, reader=READER, publisher_a=()):
    completed = 0
    admitted = 0
    violations = []
    for order in schedules(reader, publisher_a):
        # A publishes first and pauses; B must join the SC order by reading
        # that true value before publishing its own transition.
        if publisher_a and order.index(('a', 'mark')) > order.index(('c', 'mark')):
            continue
        used, active, closed, exclusive = initial_used, False, False, False
        producing = False
        checks, permitted = None, None
        valid, violation = True, False
        for actor, event in order:
            if actor == 'r':
                if event == 'enter':
                    active = True
                elif event == 'summary':
                    checks = used
                elif event == 'check':
                    permitted = not (checks and closed)
                elif event == 'body':
                    producing = permitted
                    violation |= permitted and exclusive
                elif event == 'exit':
                    active = False
                    producing = False
            elif actor == 'a':
                used = event == 'mark'
            elif event == 'mark':
                if publish_summary:
                    used = True
            elif event == 'close':
                closed = True
            elif event == 'scan':
                if active:
                    valid = False
                    break
            elif event == 'critical':
                exclusive = True
                violation |= producing
            elif event == 'release':
                exclusive, closed = False, False
        if valid:
            completed += 1
            admitted += bool(permitted)
            if violation:
                violations.append(['%s:%s' % item for item in order])
    return {'completed_orders': completed, 'admitted_orders': admitted,
            'violation_count': len(violations), 'first_violation': next(iter(violations), None)}


class SummaryBoundary(unittest.TestCase):
    def test_first_publication_cannot_overlap_a_fast_admitted_body(self):
        result = evaluate()
        self.assertGreater(result['completed_orders'], 0)
        self.assertGreater(result['admitted_orders'], 0)
        self.assertLess(result['admitted_orders'], result['completed_orders'])
        self.assertEqual(result['violation_count'], 0)

    def test_published_summary_keeps_the_original_control_check(self):
        self.assertEqual(evaluate(initial_used=True)['violation_count'], 0)
        self.assertEqual(evaluate(publisher_a=('mark',))['violation_count'], 0)

    def test_an_unmarked_state_publisher_is_a_real_counterexample(self):
        result = evaluate(publish_summary=False)
        self.assertGreater(result['violation_count'], 0)
        # A completion/resume that resets the sticky bit can erase B's SC
        # true observation. This mutation must never be used as deactivation.
        self.assertGreater(evaluate(publisher_a=('mark', 'reset'))['violation_count'], 0)

    def test_summary_before_activity_announcement_breaks_the_handshake(self):
        # This is an explicitly invalid ordering, not a claim to exhaust all
        # executions of any weaker Rust Ordering. It demonstrates why moving
        # the summary read before the existing SC announcement is forbidden.
        result = evaluate(reader=('summary', 'check', 'enter', 'body', 'exit'))
        self.assertGreater(result['violation_count'], 0)


if __name__ == '__main__':
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(SummaryBoundary)
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    print(json.dumps({'schema': 'pr158-admission-summary-sc-model-v1',
        'candidate': evaluate(), 'already_used': evaluate(initial_used=True),
        'publisher_handoff': evaluate(publisher_a=('mark',)),
        'negative_unmarked': evaluate(publish_summary=False),
        'negative_reset': evaluate(publisher_a=('mark', 'reset')),
        'negative_before_announcement': evaluate(reader=('summary', 'check', 'enter', 'body', 'exit')),
        'product_executions': 0, 'performance_accepted': False}, sort_keys=True))
    raise SystemExit(0 if result.wasSuccessful() else 1)
