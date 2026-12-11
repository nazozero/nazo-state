use super::{Args, Decoder, Frame};
use std::panic::{AssertUnwindSafe, catch_unwind};

const BYTES: &[u8] = b"\0one\xff\r\ntail";
const SPANS: &[(usize, usize)] = &[(0, 4), (4, 4), (4, 7), (7, 11)];
pub(super) const WORDS: &[&[u8]] = &[b"\0one", b"", b"\xff\r\n", b"tail"];

// This independent expectation is also usable by the candidate's new view.
// The common parent does not invent or call a borrowed-view constructor.
pub(super) fn check_view(args: Args<'_>) {
    assert_eq!(args.len(), WORDS.len());
    for (index, word) in WORDS.iter().enumerate() {
        assert_eq!(args.get(index), Some(*word));
        assert_eq!(args.at(index), *word);
    }
    assert_eq!(args.get(WORDS.len()), None);
    assert_eq!(args.get(usize::MAX), None);
    for start in 0..=WORDS.len() {
        assert_eq!(args.tail(start).collect::<Vec<_>>(), &WORDS[start..]);
    }
    let mut tail = args.tail(0);
    assert_eq!(tail.size_hint(), (4, Some(4)));
    assert_eq!(tail.nth(1), Some(WORDS[1]));
    assert_eq!(tail.len(), 2);
    assert_eq!(tail.clone().collect::<Vec<_>>(), &WORDS[2..]);
    assert_eq!(tail.next(), Some(WORDS[2]));
    assert_eq!(tail.last(), Some(WORDS[3]));
    let mut exhausted = args.tail(0);
    assert_eq!(exhausted.nth(usize::MAX), None);
    assert_eq!(exhausted.len(), 0);
    assert_eq!(exhausted.next(), None);
    assert_eq!(args.tail(4).last(), None);
    assert_eq!(args.tail(0).count(), 4);
    assert_eq!(
        args.tail(0).fold(Vec::new(), |mut all, word| {
            all.extend_from_slice(word);
            all
        }),
        BYTES
    );
    assert!(catch_unwind(|| args.at(4)).is_err());
    assert!(catch_unwind(|| args.tail(5)).is_err());
    #[cfg(all(feature = "search", feature = "cluster"))]
    {
        assert_eq!(args.skip(1).tail(0).collect::<Vec<_>>(), &WORDS[1..]);
        assert_eq!(args.skip(4).len(), 0);
        assert!(catch_unwind(|| args.skip(5)).is_err());
    }
}

#[test]
fn spans_preserve_binary_empty_and_iterator_contract() {
    check_view(Args::from_spans(BYTES, SPANS));
}

#[test]
fn invalid_spans_keep_lazy_access_and_consumption_order() {
    let args = Args::from_spans(b"ab", &[(0, 1), (9, 10), (1, 2)]);
    assert_eq!(args.get(0), Some(b"a".as_slice()));
    assert_eq!(args.get(3), None);
    // Map applies its mapper while consuming skipped descriptors too. A
    // mapping panic leaves the underlying descriptor consumed, like next.
    let mut nth = args.tail(0);
    assert!(catch_unwind(AssertUnwindSafe(|| nth.nth(2))).is_err());
    assert_eq!(nth.len(), 1);
    assert_eq!(nth.next(), Some(b"b".as_slice()));
    assert!(catch_unwind(|| args.tail(0).last()).is_err());
    let mut last = args.tail(0);
    assert!(catch_unwind(AssertUnwindSafe(|| last.by_ref().last())).is_err());
    assert_eq!(last.len(), 1);
    assert_eq!(last.next(), Some(b"b".as_slice()));
    assert!(catch_unwind(|| args.get(1)).is_err());
    assert!(catch_unwind(|| args.tail(0).count()).is_err());
    let mut count = args.tail(0);
    assert!(catch_unwind(AssertUnwindSafe(|| count.by_ref().count())).is_err());
    assert_eq!(count.len(), 1);
    assert_eq!(count.next(), Some(b"b".as_slice()));
    let mut tail = args.tail(0);
    assert_eq!(tail.next(), Some(b"a".as_slice()));
    assert!(catch_unwind(AssertUnwindSafe(|| tail.next())).is_err());
    assert_eq!(tail.len(), 1);
    assert_eq!(tail.next(), Some(b"b".as_slice()));
}

#[test]
fn decoder_and_inline_arguments_preserve_the_same_view() {
    let frame = b"*4\r\n$4\r\n\0one\r\n$0\r\n\r\n$3\r\n\xff\r\n\r\n$4\r\ntail\r\n";
    let mut decoder = Decoder::default();
    assert!(matches!(decoder.parse(frame), Ok(Some(Frame::Command(end))) if end == frame.len()));
    check_view(decoder.command(frame));
    let inline = b"\"\\x00one\" \"\" \"\\xff\\r\\n\" tail\r\n";
    let mut decoder = Decoder::default();
    assert!(matches!(decoder.parse(inline), Ok(Some(Frame::Inline(end))) if end == inline.len()));
    check_view(decoder.inline_command());
}

pub(super) fn record_layout(kind: &str, args: Args<'_>) {
    let tail = args.tail(0);
    println!(
        "ARGV_LAYOUT {{\"kind\":\"{}\",\"pointer_bits\":{},\"args_bytes\":{},\"args_align\":{},\"option_bytes\":{},\"iterator_bytes\":{},\"iterator_align\":{}}}",
        kind,
        usize::BITS,
        std::mem::size_of::<Args<'_>>(),
        std::mem::align_of::<Args<'_>>(),
        std::mem::size_of::<Option<Args<'_>>>(),
        std::mem::size_of_val(&tail),
        std::mem::align_of_val(&tail),
    );
}

#[test]
fn record_real_args_and_iterator_layout() {
    record_layout("spans", Args::from_spans(BYTES, SPANS));
}
