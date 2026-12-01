"""Check the healthy af3f425 single-journal admission model, with four callers."""

from collections import deque
from dataclasses import dataclass
from typing import Iterator


CALLERS = 4


@dataclass(frozen=True)
class State:
    # Caller sets are bit masks. Previous is history and can overlap any set.
    previous: int = 0
    active: int = 0
    pending: int = 0
    completed_not_returned: int = 0
    sync_returned: bool = False


def successors(state: State) -> Iterator[State]:
    previous = state.previous
    active = state.active
    pending = state.pending
    completing = state.completed_not_returned
    synced = state.sync_returned

    assert not (active & pending or completing & (active | pending))
    assert not synced or active

    if active and not synced:
        # The real sync syscall has returned successfully; the journal is still taken.
        yield State(previous, active, pending, completing, True)
    if synced:
        # Under the state mutex, finish advances the completed ticket AND restores
        # the journal. It then drops the mutex before notify_all.
        yield State(active, 0, pending, completing | active)
    if not active and pending:
        # An eligible pending follower wins the mutex before the next new arrival.
        # A follower with an already completed ticket returns at the earlier check.
        yield State(previous, pending, 0, completing)

    for caller in range(CALLERS):
        bit = 1 << caller
        if completing & bit:
            # Includes follower wake, append return, publication, unlock and API
            # return. Allow it as early as release, or arbitrarily late.
            yield State(previous, active, pending, completing ^ bit, synced)
        elif not (active | pending) & bit:
            # Idle caller's next request reaches append. A new arrival can win the
            # journal before a notified follower, including before notify_all runs.
            if active:
                yield State(previous, active, pending | bit, completing, synced)
            else:
                # Push and take all pending occur in ONE mutex critical section.
                yield State(previous, pending | bit, 0, completing)


def main() -> None:
    initial = State()
    states = {initial}
    queue = deque([initial])
    pairs: set[tuple[int, int]] = set()
    transitions = 0

    while queue:
        state = queue.popleft()
        for following in successors(state):
            transitions += 1
            if state.previous and not state.active and following.active:
                pairs.add((state.previous, following.active))
            if following not in states:
                states.add(following)
                queue.append(following)

    for previous, following in pairs:
        recycled = (previous & following).bit_count()
        assert max(0, previous.bit_count() + following.bit_count() - CALLERS) <= recycled <= 1
        assert previous.bit_count() + following.bit_count() <= CALLERS + 1

    size_pairs = sorted({(old.bit_count(), new.bit_count()) for old, new in pairs})
    assert len(pairs) == 158
    assert (1, 4) in size_pairs and (4, 1) in size_pairs
    print(f"callers={CALLERS} reachable_states={len(states)} transitions={transitions}")
    print(f"ordered_nonempty_adjacent_set_pairs={len(pairs)}")
    print(f"max_adjacent_intersection={max((old & new).bit_count() for old, new in pairs)}")
    print(f"max_adjacent_size_sum={max(old.bit_count() + new.bit_count() for old, new in pairs)}")
    print(f"reachable_size_pairs={size_pairs}")


if __name__ == "__main__":
    main()
