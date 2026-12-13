#!/usr/bin/env python3
"""Bounded x86 store-buffer counterexample for a proposed Release-only exit.

This models the no-monitor Activity::drop and the controller's final scan.
It is not a complete Rust memory-model proof or a product performance test.
"""
from collections import deque
import json


def explore(sequential_exit):
    # reader_pc, controller_pc, executing, transition, buffered_exit, wake, parked
    initial = (0, 0, True, False, False, False, False)
    todo = deque([(initial, [])])
    seen = {initial}
    counterexample = None
    while todo:
        state, path = todo.popleft()
        r, c, active, transition, buffered, wake, parked = state
        if r == c == 2 and not active and not buffered and parked and not wake:
            counterexample = path
            break
        steps = []
        if r == 0:
            if sequential_exit:
                steps.append(((1, c, False, transition, False, wake, parked),
                              'reader: SeqCst exit is visible before subsequent load'))
            else:
                steps.append(((1, c, active, transition, True, wake, parked),
                              'reader: Release exit remains in its store buffer'))
        elif r == 1:
            steps.append(((2, c, active, transition, buffered, wake or transition, parked),
                          f'reader: transition load={transition}; unpark={transition}'))
        if c == 0:
            steps.append(((r, 1, active, True, buffered, wake, parked),
                          'controller: publish transition with SeqCst store'))
        elif c == 1:
            steps.append(((r, 2, active, transition, buffered, wake, active),
                          f'controller: final executing load={active}; park={active}'))
        if buffered:
            steps.append(((r, c, False, transition, False, wake, parked),
                          'reader store buffer drains after the final scan'))
        for successor, event in steps:
            if successor not in seen:
                seen.add(successor)
                todo.append((successor, path+[event]))
    return {'states': len(seen), 'counterexample': counterexample}


if __name__ == '__main__':
    original, weakened = explore(True), explore(False)
    assert original['counterexample'] is None
    assert weakened['counterexample'] is not None
    print(json.dumps({'scope': __doc__, 'original_seqcst': original,
                      'proposed_release': weakened,
                      'decision': 'Reject Release-only exit. Keep existing SeqCst/park-unpark handshake; no product source changed.'},
                     indent=2, sort_keys=True))
