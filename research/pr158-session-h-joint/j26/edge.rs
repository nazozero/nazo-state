    #[test]
    fn saturated_lanes_cannot_turn_into_wraparound_or_a_marker() {
        let t=Totals::default();
        t.owner.store(BUSY,SeqCst);
        let l=&t.lanes[2];
        for i in 0..4 {l.0[i].store(BUSY-1,SeqCst);}
        l.add(0,&t.payload,73);
        l.add(2,&t.keys,1);
        assert!(l.0.iter().all(|v|v.load(SeqCst)==BUSY-1));
        assert_eq!((t.read().payload_bytes,t.freeze().keys),(73,1));
        l.add(0,&t.payload,73usize.wrapping_neg());
        l.add(2,&t.keys,usize::MAX);
        assert_eq!(t.read(),MemoryUsage::default());
    }
    #[test]
    fn a_pin_sends_even_the_late_writer_to_the_primary() {
        let t=Totals::default();
        t.owner.store(BUSY,SeqCst);
        let l=&t.lanes[0];
        l.add(0,&t.payload,9);
        let old=l.0[0].swap(BUSY,SeqCst);
        l.add(0,&t.payload,13);
        assert_eq!(l.0[0].load(SeqCst),BUSY);
        assert_eq!(t.payload.load(SeqCst),13);
        l.0[0].store(old,SeqCst);
        l.add(0,&t.payload,21usize.wrapping_neg());
        assert_eq!(t.read().payload_bytes,1);
        assert_eq!(t.freeze(),t.read());
    }
