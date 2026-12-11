// Additional error-only main. The allocator and complete lifetime functions
// above remain byte-identical to the frozen 22-case mechanism probe.
fn main() {
    println!("{{\"schema\":\"resp3-error-drop-byte-ledger-v1\",\"mechanism_only\":true,\"cases\":3,\"rows\":36,\"input_and_print_allocations_excluded\":true,\"rss_or_allocator_usable_bytes\":false,\"realloc_internal_overlap_observable\":false}}");
    for (label, streamed, bad) in [
        ("fixed-error-first", false, 0usize),
        ("streamed-error-middle", true, 32),
        ("fixed-error-last", false, 64),
    ] {
        let case = Case { label, argc: 65, shape: Shape::Plain, legal: false };
        let mut input = b"|0\r\n".to_vec();
        input.extend_from_slice(if streamed { b"*?\r\n" } else { b"*65\r\n" });
        for index in 0..case.argc {
            if index == bad {
                input.extend_from_slice(b"|1\r\n+discard\r\n$?\r\n;1\r\nv\r\n;0\r\n#t\r\n");
            } else if index == 0 {
                bulk(&mut input, b"MGET");
            } else {
                // Attribute metadata and chunks own nested Vec allocations;
                // the first Err must drop both prior results and remaining args.
                input.extend_from_slice(b"|1\r\n+metadata\r\n*2\r\n+v\r\n+x\r\n$?\r\n;1\r\nk\r\n;1\r\nz\r\n;0\r\n");
            }
        }
        if streamed { input.extend_from_slice(b".\r\n"); }
        for step in [0, 37] {
            let before = parent(&input, step);
            let after = candidate(&input, step);
            assert_eq!(after.meaning, before.meaning);
            assert_eq!(before.meaning.status, "expected bulk command argument");
            for (arm, record) in [("parent", before), ("candidate", after)] {
                assert_eq!(record.released.live, 0);
                assert_eq!(record.released.alloc, record.released.dealloc);
                for (stage, counts) in [("after-normalize", record.normalized), ("ready-for-command", record.ready), ("released", record.released)] {
                    check_counts(counts);
                    print_counts(case, arm, input.len(), step, stage, record, counts);
                }
            }
        }
    }
}
