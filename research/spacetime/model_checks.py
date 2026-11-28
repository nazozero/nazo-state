#!/usr/bin/env python3
"""Bounded witnesses; these complement, and do not replace, written proofs."""
import itertools
import json


def main():
    results = []

    # Any scalar threshold yields nested prefixes. Independent product cuts
    # require the two crossing singleton sets below.
    a, b = (1, 0), (0, 1)
    cuts = [{v for v in [a, b] if all(x <= y for x, y in zip(v, f))}
            for f in [a, b]]
    assert cuts == [{a}, {b}]
    representable_orders = 0
    for order in itertools.permutations([a, b]):
        prefixes = [set(order[:i]) for i in range(3)]
        representable_orders += all(cut in prefixes for cut in cuts)
    assert representable_orders == 0
    results.append(dict(claim="one_scalar_threshold_for_product_cuts", rejected=True,
                        exhaustive_orders=2, satisfying_orders=0))

    # With independent deadlines, the first due record may occupy any key rank.
    due_positions = set()
    for deadlines in itertools.permutations(range(1, 5)):
        due_positions.add(deadlines.index(1))
    assert due_positions == set(range(4))
    results.append(dict(claim="key_order_alone_predicts_expiry", rejected=True,
                        deadline_permutations=24, possible_first_due_ranks=4))

    # Soundness of conservative minima under all short deadline transformations.
    # None represents infinity, including empty cells; MAX is a finite value.
    maximum = 2**64 - 1
    values = [0, 1, 2, maximum, None]
    rank = lambda d: maximum + 1 if d is None else d
    checked = 0
    for old, other, new, now in itertools.product(values, values, values, values[:-1]):
        old_min = min([old, other], key=rank)
        conservative = min([old_min, new], key=rank)
        current_min = min([new, other], key=rank)
        assert rank(conservative) <= rank(current_min)
        if rank(current_min) <= now:
            assert rank(conservative) <= now
        checked += 1
    results.append(dict(claim="conservative_cell_minimum_never_misses_due_record",
                        checked_transitions=checked, passed=True))

    # Extending the minimum can force one stale scan; keeping old summaries
    # without repair is not a bound on physical work.
    deadlines = [1, 100]
    stale_min = min(deadlines)
    deadlines[0] = 100
    assert stale_min <= 1 and not any(d <= 1 for d in deadlines)
    results.append(dict(claim="extension_can_leave_false_due_certificate", witness=True))

    # Decreasing a deadline without lowering the summary misses a due record.
    deadlines = [100, 100]
    stale_min = min(deadlines)
    deadlines[0] = 1
    assert stale_min > 1 and any(d <= 1 for d in deadlines)
    results.append(dict(claim="deadline_decrease_without_summary_update", rejected=True))

    # Even atomic_min followed by CAS cannot safely raise a stale global bound
    # without detecting updates that leave the old minimum numerically unchanged.
    global_bound = 3
    cleaner_observation = 100
    newly_published_deadline = 5
    global_bound = min(global_bound, newly_published_deadline)  # remains 3
    cas_expected = 3
    if global_bound == cas_expected:
        global_bound = cleaner_observation
    assert newly_published_deadline <= 5 < global_bound
    results.append(dict(claim="atomic_min_plus_value_cas_is_sufficient_for_upward_repair",
                        rejected=True, stale_bound=3, concurrent_deadline=5,
                        incorrectly_published_bound=100))

    reader_entered_at, deadline, now, reader_exited = 1, 2, 3, False
    assert reader_entered_at < deadline <= now and not reader_exited
    results.append(dict(claim="expired_implies_safe_to_free", rejected=True,
                        reason="reader may still hold a borrow"))

    old_record_generation, current_generation = 0, 0
    for _ in range(4):
        current_generation = (current_generation + 1) % 4
    assert current_generation == old_record_generation
    results.append(dict(claim="wrapping_generation_never_resurrects", rejected=True,
                        modulus=4, invalidations=4))

    # A common lease cannot encode two independently expiring members by itself.
    assert 3 <= 5 < 8
    results.append(dict(claim="one_lease_for_independent_deadlines", rejected=True,
                        deadlines=[3, 8], observation_time=5))

    published, durable_prefix, commit_position = True, 6, 7
    assert published and commit_position > durable_prefix
    results.append(dict(claim="volatile_publication_implies_durability", rejected=True))

    # Lazy key-only timer tokens can target a replacement incarnation.
    token_key, token_deadline = 7, 3
    replacement = {7: dict(incarnation=2, deadline=100)}
    assert token_deadline <= 3 < replacement[token_key]["deadline"]
    results.append(dict(claim="key_only_stale_expiry_token_can_delete_current_version",
                        witness=True))

    print(json.dumps(dict(schema=1, cases=results), indent=2))


if __name__ == "__main__":
    main()
