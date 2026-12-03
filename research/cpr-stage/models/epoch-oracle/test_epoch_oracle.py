import unittest

from epoch_oracle import (
    build_result,
    enumerate_manifest_freshness_cases,
    enumerate_local_recoveries,
    enumerate_schedules,
    safe_protocol_audit,
)


class EpochCrashOracleTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.result = build_result()
        cls.cases = cls.result["minimal_counterexamples"]

    def test_safe_dag_exhaustively_survives_every_crash_cut(self):
        self.assertEqual(len(enumerate_schedules()), 12)
        audit = safe_protocol_audit()
        self.assertEqual(audit["ordered_crash_cutpoints"], 132)
        self.assertEqual(audit["manifest_outcomes_checked"], 144)
        self.assertTrue(audit["all_outcomes_recoverable"])
        self.assertTrue(audit["no_acknowledged_epoch_lost"])

    def test_same_epoch_and_crc_allow_mixed_shard_generations(self):
        case = self.cases["same_epoch_is_not_atomic_publish"]
        self.assertEqual(case["selected_generations"], [1, 0])
        self.assertTrue(case["selected_frames_crc_valid"])
        self.assertFalse(case["logical_transaction_atomic"])

    def test_partial_write_partial_sync_and_both_sync_states_are_enumerated(self):
        statuses = self.result["enumerations"]["shard_storage_statuses_per_shard"]
        self.assertIn("partial_write_crc_invalid", statuses)
        self.assertIn("complete_write_unsynced", statuses)
        self.assertIn("sync_completed", statuses)
        self.assertEqual(self.result["enumerations"]["shard_status_pairs"], 16)
        self.assertEqual(len(enumerate_local_recoveries()), 25)

    def test_manifest_before_all_shard_syncs_can_publish_partial_epoch(self):
        case = self.cases["manifest_after_partial_shard_sync"]
        self.assertEqual(case["recovered_generations"], [1, 0])
        self.assertTrue(case["all_selected_frames_crc_valid"])
        self.assertFalse(case["logical_transaction_atomic"])

    def test_io_uring_write_then_fsync_submission_is_not_ordering(self):
        case = self.cases["io_uring_write_fsync_reordering"]
        self.assertEqual(case["completion_order"], ["fsync_cqe:s0", "write_cqe:s0"])
        self.assertTrue(case["strong_ack_lost_update"])

    def test_directory_sync_is_the_manifest_strong_ack_boundary(self):
        case = self.cases["rename_before_directory_sync"]
        self.assertEqual(case["possible_recovered_generations"], [0, 1])
        self.assertTrue(case["old_generation_retained"])
        self.assertFalse(case["strong_ack_returned"])
        self.assertTrue(case["valid_outcomes"])

    def test_ack_before_directory_sync_can_lose_new_manifest(self):
        case = self.cases["ack_before_directory_sync_can_lose_manifest"]
        self.assertFalse(case["manifest_dir_sync_completed"])
        self.assertTrue(case["old_generation_retained"])
        self.assertTrue(case["acknowledged_update_can_be_lost"])

    def test_write_completion_only_ack_is_weak(self):
        case = self.cases["write_complete_ack_is_not_power_loss_durable"]
        self.assertEqual(case["shard_syncs_completed"], [])
        self.assertFalse(case["acknowledged_update_survives_power_loss"])

    def test_old_base_cannot_be_reclaimed_before_manifest_is_durable(self):
        case = self.cases["premature_old_generation_reclaim"]
        self.assertFalse(case["manifest_dir_sync_completed"])
        self.assertFalse(case["old_generation_retained"])
        self.assertFalse(case["old_manifest_outcome_recoverable"])

    def test_crc_does_not_detect_stale_valid_generation(self):
        case = self.cases["crc_does_not_prove_generation_freshness"]
        self.assertEqual(len(enumerate_manifest_freshness_cases()), 4)
        self.assertTrue(case["manifest_crc_valid"])
        self.assertEqual(case["returned_ack_epoch"], 1)
        self.assertEqual(case["recovered_manifest_epoch"], 0)
        self.assertTrue(case["violates_strong_ack"])

    def test_dependency_closure_prevents_durable_read_after_write_suffix(self):
        case = self.cases["read_after_write_dependency"]
        self.assertEqual(case["recovered"], {"x": 0, "y": 1})
        self.assertFalse(case["read_from_closed"])

    def test_no_iouring_or_hardware_execution_is_claimed(self):
        self.assertIn("no engine or hardware execution", self.result["oracle"])
        self.assertIn("specific kernel/filesystem/device crash behavior", self.result["not_proved"])


if __name__ == "__main__":
    unittest.main()
