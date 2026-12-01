"""Enumerate atomic afterimage histories and two independently captured shard images.

A position is the number of *entire* committed frames in a prefix. Each shard
has one key. Snapshots include absence. Recovery builds a private state.
Run: python3 model.py > model.json
"""
import itertools
import json

KEEP = "keep"
ABSENT = None
FRAMES = tuple(frame for frame in itertools.product((KEEP, ABSENT, 0, 1), repeat=2)
               if frame != (KEEP, KEEP))
SEEDS = ((ABSENT, ABSENT), (0, 1))
DEPTH = 3


def apply(state, frame):
    return tuple(old if op == KEEP else op for old, op in zip(state, frame))


def replay(image, suffix):
    for frame in suffix:
        image = apply(image, frame)
    return image


def compose(states, cuts):
    return tuple(states[cut][shard] for shard, cut in enumerate(cuts))


def enumerate_histories():
    checks = dict(histories=0, anchored_recoveries=0, mixed_cuts=0,
                  delete_then_put_histories=0, crash_between_captures=0)
    for seed, length in itertools.product(SEEDS, range(DEPTH + 1)):
        for frames in itertools.product(FRAMES, repeat=length):
            states = [seed]
            for frame in frames:
                states.append(apply(states[-1], frame))
            checks["histories"] += 1
            if any(any(frames[i][s] is ABSENT and frames[j][s] in (0, 1)
                       for i in range(j)) for j in range(length) for s in range(2)):
                checks["delete_then_put_histories"] += 1
            for cuts in itertools.product(range(length + 1), repeat=2):
                image = compose(states, cuts)
                for anchor in range(min(cuts) + 1):
                    assert replay(image, frames[anchor:]) == states[-1]
                    checks["anchored_recoveries"] += 1
                    checks["mixed_cuts"] += cuts[0] != cuts[1]
                # Planned cuts straddle this crash. Future fragments cannot be used.
                for crash in range(min(cuts) + 1, max(cuts)):
                    # An atomic replacement descriptor still names the old complete pair.
                    assert replay(seed, frames[:crash]) == states[crash]
                    # Independently published fragments may mix generations.
                    # Here each old fragment is the seed, so the common anchor is 0.
                    available = tuple(cut if cut <= crash else 0 for cut in cuts)
                    assert replay(compose(states, available), frames[:crash]) == states[crash]
                    checks["crash_between_captures"] += 1
    return checks


def counterexamples():
    before = (0, 0)
    both = (1, 1)
    committed = apply(before, both)
    mixed = compose([before, committed], (0, 1))
    assert replay(mixed, [both]) == committed
    assert replay(mixed, []) != committed

    frames = [(ABSENT, KEEP), (1, KEEP), (ABSENT, KEEP)]
    expected = replay(before, frames)
    missing_delete = replay(before, frames[:-1])
    reverse_order = replay(before, [frames[0], frames[2], frames[1]])
    assert expected != missing_delete and expected != reverse_order

    # An increment on both keys, already reflected in the second captured shard.
    incremented = tuple(value + 1 for value in before)
    relative_image = compose([before, incremented], (0, 1))
    doubled = tuple(value + 1 for value in relative_image)
    assert doubled != incremented

    return {
        "anchor_advanced_past_older_shard": {
            "initial": before, "frames": [both], "cuts": [0, 1], "end": 1,
            "incorrect_anchor": 1, "recovered": mixed, "expected": committed},
        "expose_before_replay": {
            "observable_torn_image": mixed, "valid_atomic_states": [before, committed]},
        "delete_reinsert_delete": {
            "initial": before, "frames": frames, "expected": expected,
            "omit_last_delete": missing_delete, "swap_last_two_frames": reverse_order},
        "relative_increment_replayed_twice": {
            "initial": before, "frames": ["increment both"], "cuts": [0, 1],
            "before_replay": relative_image, "recovered": doubled, "expected": incremented},
    }


if __name__ == "__main__":
    print(json.dumps({
        "encoding": "frame slots are keep, null (delete), or 0/1 (absolute put)",
        "scope": {"shards": 2, "keys_per_shard": 1, "seeds": SEEDS,
                  "atomic_frames": len(FRAMES), "max_frames": DEPTH},
        "checks": enumerate_histories(), "counterexamples": counterexamples(),
        "excluded": ["TTL and clocks", "side effects and relative operation support",
                     "real locking and concurrent implementation",
                     "durable naming, file faults and media corruption",
                     "storage, memory, latency and recovery-time bounds"],
    }, indent=2))
