// Research-only additions to a complete copied codec. Not product code and
// never compiled into the unmodified allocation probe or correctness harness.
static RESEARCH_INPUT_LEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static RESEARCH_INPUT_CAP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static RESEARCH_INPUT_PTR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static RESEARCH_COLLECT_LEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static RESEARCH_COLLECT_CAP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static RESEARCH_COLLECT_PTR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn research_input(args: &Vec<Frame<'_>>) {
    use std::sync::atomic::Ordering::Relaxed;
    RESEARCH_INPUT_LEN.store(args.len(), Relaxed);
    RESEARCH_INPUT_CAP.store(args.capacity(), Relaxed);
    RESEARCH_INPUT_PTR.store(args.as_ptr() as usize, Relaxed);
}

fn research_collected(spans: &Vec<(usize, usize)>) {
    use std::sync::atomic::Ordering::Relaxed;
    RESEARCH_COLLECT_LEN.store(spans.len(), Relaxed);
    RESEARCH_COLLECT_CAP.store(spans.capacity(), Relaxed);
    RESEARCH_COLLECT_PTR.store(spans.as_ptr() as usize, Relaxed);
}

pub(crate) fn research_layout_reset() {
    use std::sync::atomic::Ordering::Relaxed;
    for field in [&RESEARCH_INPUT_LEN, &RESEARCH_INPUT_CAP, &RESEARCH_INPUT_PTR,
                  &RESEARCH_COLLECT_LEN, &RESEARCH_COLLECT_CAP, &RESEARCH_COLLECT_PTR] {
        field.store(0, Relaxed);
    }
}

pub(crate) fn research_layout_read() -> [usize; 6] {
    use std::sync::atomic::Ordering::Relaxed;
    [RESEARCH_INPUT_LEN.load(Relaxed), RESEARCH_INPUT_CAP.load(Relaxed), RESEARCH_INPUT_PTR.load(Relaxed),
     RESEARCH_COLLECT_LEN.load(Relaxed), RESEARCH_COLLECT_CAP.load(Relaxed), RESEARCH_COLLECT_PTR.load(Relaxed)]
}
