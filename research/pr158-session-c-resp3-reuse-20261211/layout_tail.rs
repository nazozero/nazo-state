fn main() {
    println!("{{\"schema\":\"resp3-consuming-layout-v1\",\"instrumented_diagnostic\":true,\"allocation_probe_modified\":false,\"same_address_is_not_a_realloc_no_copy_proof\":true}}");
    // CASES_FROM_FROZEN_PROBE
    for case in cases {
        let input = wire(case);
        for step in [0, if input.len() <= 2048 { 1 } else { 16 * 1024 }] {
            let mut parent = reference_codec::Decoder::default();
            let before = drive(&input, step, |prefix| parent.normalize_request(prefix, reference_codec::RespVersion::Resp3));
            resp_codec::research_layout_reset();
            let mut candidate = resp_codec::Decoder::default();
            let after = drive(&input, step, |prefix| candidate.normalize_command(prefix, resp_codec::RespVersion::Resp3));
            let shape = resp_codec::research_layout_read();
            let mut parent_span_cap = 0;
            let mut parent_wire_cap = 0;
            let mut candidate_wire_cap = 0;
            let mut final_len = 0;
            let mut final_cap = 0;
            let mut final_ptr = 0;
            let observed = match (before, after) {
                (Ok(Some((wire, used))), Ok(Some((request, consumed)))) => {
                    assert_eq!(wire, request.wire);
                    assert_eq!(used, consumed);
                    let mut parser = resp::Decoder::default();
                    assert!(matches!(parser.parse(&wire), Ok(Some(resp::Frame::Command(end))) if end == wire.len()));
                    let old = meaning(&wire, used, parser.command(&wire));
                    let new = meaning(&request.wire, consumed, resp::Args::from_spans(&request.wire, &request.spans));
                    assert_eq!(old, new);
                    parent_span_cap = parser.research_spans_capacity();
                    parent_wire_cap = wire.capacity();
                    candidate_wire_cap = request.wire.capacity();
                    final_len = request.spans.len();
                    final_cap = request.spans.capacity();
                    final_ptr = request.spans.as_ptr() as usize;
                    assert_eq!(shape[0], case.argc);
                    assert_eq!(shape[3], case.argc);
                    assert_eq!(final_len, case.argc);
                    old
                }
                (Err(reference_codec::CodecError::Limit), Err(resp_codec::CodecError::Limit)) => {
                    assert!(!case.legal);
                    Meaning { status: "limit", ..Meaning::default() }
                }
                _ => panic!("layout result differs for {}", case.label),
            };
            println!("{{\"case\":\"{}\",\"prefix_step\":{},\"raw_input_bytes\":{},\"legal\":{},\"status\":\"{}\",\"used\":{},\"wire_bytes\":{},\"argc\":{},\"payload_bytes\":{},\"wire_hash_fnv1a64\":\"{:016x}\",\"argument_hash_fnv1a64\":\"{:016x}\",\"frame_size\":{},\"frame_align\":{},\"span_size\":{},\"span_align\":{},\"input_len\":{},\"input_capacity\":{},\"collected_len\":{},\"collected_capacity\":{},\"final_len\":{},\"final_capacity\":{},\"input_collect_same_address\":{},\"collect_final_same_address\":{},\"parent_span_capacity\":{},\"parent_wire_capacity\":{},\"candidate_wire_capacity\":{}}}",
                case.label, step, input.len(), case.legal, observed.status, observed.used, observed.wire_bytes, observed.argc,
                observed.payload_bytes, observed.wire_hash, observed.argument_hash,
                std::mem::size_of::<resp_codec::Frame<'static>>(), std::mem::align_of::<resp_codec::Frame<'static>>(),
                std::mem::size_of::<(usize, usize)>(), std::mem::align_of::<(usize, usize)>(),
                shape[0], shape[1], shape[3], shape[4], final_len, final_cap,
                case.legal && shape[2] == shape[5], case.legal && shape[5] == final_ptr,
                parent_span_cap, parent_wire_cap, candidate_wire_cap);
        }
    }
}
