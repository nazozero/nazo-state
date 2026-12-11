#!/usr/bin/env python3
"""Adversarial evidence controls only; never executes a database binary."""
import copy
import json
from pathlib import Path
import tempfile
import unittest

from lua_completion_ci import load_protocol, require
from lua_completion_analyze import validate_lane, validate_concurrent, paired

PROTOCOL = Path(__file__).with_name('completion_protocol.json')


def lane(lua=False):
    return {'samples':1000,'active_seconds':5.0,'start_after_shared_start_ns':10,
        'finish_since_shared_start_ns':5000000010,'commands_per_second':200.0,
        'validated_commands':1000,'all_replies_verified':True,'latency_sample_capacity_bytes':8192,
        'latency_histogram_ns_count':[[1000,990],[2000,10]],'p50_us':1.0,'p99_us':1.0,'max_us':2.0,
        'p99_report_min_samples':10000,'p99_sample_count_gate':False,
        'cold_and_warmup_counter':33 if lua else 0,'final_counter':1033 if lua else None}


def concurrent(p):
    import hashlib
    memory={'rss_kib':1000,'pss_kib':900,'threads':3}
    snap={'target_memory':memory,'driver_memory':memory,'target_process_cpu_ns':1000000,'driver_process_cpu_ns':1000000}
    return {'role':'parent','mode':'memory','protocol':'RESP2','server':{'pid':42,'normal_shutdown':True,'exit_code':0},'reopen':None,
        'result':{'schema':'pr158.lua-completion-interference.v1','status':'ok','label':'parent','mode':'memory','protocol':'RESP2',
        'path':'tcp','workload':'get_with_lua','connections':2,'pipeline':1,'target_pid':42,
        'requested_seconds':5,'requested_min_samples_per_lane':1000,'warmup_samples_per_lane':32,'cold_samples_per_lane':1,
        'lua_source_utf8':p['concurrent']['lua_source'],'lua_source_sha1':hashlib.sha1(p['concurrent']['lua_source'].encode()).hexdigest(),
        'lua_expected_sum':32896,'ordinary_value_hex':p['concurrent']['ordinary_value'].encode().hex(),
        'shared_elapsed_ns':5000000020,'ordinary':lane(),'lua':lane(True),'total_completed_commands':2000,
        'lua_final_value':1033,'final_state_verified':True,'ordinary_final_value_verified':True,'lua_final_value_verified':True,
        'quit_replies_verified':True,'tcp_pid_verified_by_info':True,
        'process_cpu_samples_ns':{'target_before':1000000,'target_after':9000000,'driver_before':1000000,'driver_after':3000000},
        'server_cpu_ns':8000000,'driver_total_cpu_ns':2000000,'server_cpu_ns_per_total_op':4000.0,
        'driver_cpu_ns_per_total_op':1000.0,'total_cpu_ns_per_total_op':5000.0,'ordinary_cold_ns':1000,'lua_cold_ns':1000,
        'prepare_ns':1000,'warmup_ns':1000,'connection_close_ns':1000,
        'lifecycle':{stage:copy.deepcopy(snap) for stage in ('before_prepare','after_prepare','after_cold','before_measure','after_measure','after_close')}}}


class ProtocolControls(unittest.TestCase):
    def test_frozen_protocol(self):
        self.assertEqual(load_protocol(PROTOCOL)['expected_measured_cells'],864)

    def test_reject_weakened_protocol(self):
        for key,value in [('seconds_per_cell',0.5),('blocks_per_panel',3),('expected_aa_cells',360),
            ('min_samples_per_cell',1),('p99_min_samples_reporting_floor',1000),('cargo_defaults_enabled',False),
            ('candidate_commit','0'*40),('aa_all_panels_before_ab',False)]:
            with self.subTest(key=key),tempfile.TemporaryDirectory() as folder:
                p=json.loads(PROTOCOL.read_text());p[key]=value;target=Path(folder)/'p.json';target.write_text(json.dumps(p))
                with self.assertRaises(ValueError):load_protocol(target)

    def test_reject_reduced_runtime(self):
        with tempfile.TemporaryDirectory() as folder:
            p=json.loads(PROTOCOL.read_text());p['required_actual_features']['nazo-state'].remove('search')
            target=Path(folder)/'p.json';target.write_text(json.dumps(p))
            with self.assertRaises(ValueError):load_protocol(target)


class EvidenceControls(unittest.TestCase):
    def setUp(self):self.p=load_protocol(PROTOCOL)

    def test_complete_lane(self):
        self.assertEqual(validate_lane(lane(),self.p,5000000020),1000)

    def test_tail_omission_rejected(self):
        value=lane();value['latency_histogram_ns_count']=[[1000,990]]
        with self.assertRaises(ValueError):validate_lane(value,self.p,5000000020)

    def test_low_sample_p99_cannot_claim_gate(self):
        value=lane();value['p99_sample_count_gate']=True
        with self.assertRaises(ValueError):validate_lane(value,self.p,5000000020)

    def test_raw_quantile_checked(self):
        value=lane();value['p99_us']=0.5
        with self.assertRaises(ValueError):validate_lane(value,self.p,5000000020)

    def test_latency_sum_cannot_exceed_active_time(self):
        value=lane();value.update(latency_histogram_ns_count=[[10000000,1000]],p50_us=10000,p99_us=10000,max_us=10000)
        with self.assertRaises(ValueError):validate_lane(value,self.p,5000000020)

    def test_active_lane_cannot_extend_after_shared_stop(self):
        with self.assertRaises(ValueError):validate_lane(lane(),self.p,4999999999)

    def test_complete_concurrent(self):
        self.assertEqual(validate_concurrent(concurrent(self.p),self.p)['total_cpu_ns_per_total_op'],5000)

    def test_raw_cpu_denominator(self):
        row=concurrent(self.p);row['result']['total_cpu_ns_per_total_op']=10000
        with self.assertRaises(ValueError):validate_concurrent(row,self.p)

    def test_lost_acknowledged_write(self):
        row=concurrent(self.p);row['result']['lua_final_value']-=1
        with self.assertRaises(ValueError):validate_concurrent(row,self.p)

    def test_early_shutdown_rejected(self):
        row=concurrent(self.p);row['server']['normal_shutdown']=False
        with self.assertRaises(ValueError):validate_concurrent(row,self.p)

    def test_missing_phase_rejected(self):
        row=concurrent(self.p);del row['result']['lifecycle']['after_cold']
        with self.assertRaises(ValueError):validate_concurrent(row,self.p)

    def test_changed_public_source_rejected(self):
        row=concurrent(self.p);row['result']['lua_source_utf8']='return 1'
        with self.assertRaises(ValueError):validate_concurrent(row,self.p)

    def test_full_durable_reopen_raw_response(self):
        row=concurrent(self.p);row['mode']=row['result']['mode']='sync'
        row['reopen']={'verified':True,'server':{'normal_shutdown':True},'lua_reply_hex':b'$4\r\n1033\r\n'.hex(),
            'ordinary_reply_hex':b'$32\r\n0123456789abcdef0123456789abcdef\r\n'.hex()}
        self.assertTrue(validate_concurrent(row,self.p))
        row['reopen']['lua_reply_hex']=b'$4\r\n1032\r\n'.hex()
        with self.assertRaises(ValueError):validate_concurrent(row,self.p)

    def test_adverse_pair_retained(self):
        rows=[];metrics=[]
        for block in range(6):
            for role in ('parent','peer'):
                rows.append({'mode':'memory','block':block,'role':role})
                metrics.append({'cpu':10 if role=='peer' and block==0 else 1})
        result=paired(rows,metrics,('mode',),6,{'cpu':[.95,1.05]})[0]
        self.assertTrue(result['aa_passed']);self.assertEqual(result['pairs'][0]['ratios']['cpu'],10)
        with self.assertRaises(ValueError):paired(rows[:-1],metrics[:-1],('mode',),6,{'cpu':[.95,1.05]})
        with self.assertRaises(ValueError):paired(rows+[rows[0]],metrics+[metrics[0]],('mode',),6,{'cpu':[.95,1.05]})


if __name__=='__main__':unittest.main()
