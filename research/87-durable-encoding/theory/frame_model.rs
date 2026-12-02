//! Offline model for the NZE87F12 research envelope. No filesystem mutations.
//! rustc --edition=2024 -O frame_model.rs -o /tmp/e87-frame-model
use std::convert::TryInto;

const V1: &[u8; 8] = b"NZSTATE1";
const F12: &[u8; 8] = b"NZE87F12";
const ESC: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Format { Old, New }
#[derive(Debug, PartialEq)]
enum Error { Magic, Length, NonCanonical, Checksum }
#[derive(Debug, PartialEq)]
enum Header { Short, Ready { width: usize, len: u64, crc: u32 } }

fn u32le(b: &[u8]) -> u32 { u32::from_le_bytes(b.try_into().unwrap()) }
fn u64le(b: &[u8]) -> u64 { u64::from_le_bytes(b.try_into().unwrap()) }

// IEEE reflected CRC32. Deliberately a specification oracle, no timing claims.
fn crc32(bytes: &[u8]) -> u32 {
    let mut acc = u32::MAX;
    for &byte in bytes {
        acc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(acc & 1);
            acc = (acc >> 1) ^ (0xedb88320 & mask);
        }
    }
    !acc
}

fn make_header(format: Format, len: u64, crc: u32) -> Vec<u8> {
    let mut out = Vec::new();
    match format {
        Format::Old => {
            out.extend(len.to_le_bytes());
            out.extend((!len).to_le_bytes());
            out.extend(crc.to_le_bytes());
        }
        Format::New => {
            let token = u32::try_from(len).unwrap_or(ESC);
            out.extend(token.to_le_bytes());
            out.extend(crc.to_le_bytes());
            out.extend((!token).to_le_bytes());
            if token == ESC {
                out.extend(len.to_le_bytes());
                out.extend((!len).to_le_bytes());
            }
        }
    }
    out
}

fn header(format: Format, bytes: &[u8]) -> Result<Header, Error> {
    match format {
        Format::Old => {
            if bytes.len() < 20 { return Ok(Header::Short) }
            let len = u64le(&bytes[..8]);
            if len != !u64le(&bytes[8..16]) { return Err(Error::Length) }
            Ok(Header::Ready { width: 20, len, crc: u32le(&bytes[16..20]) })
        }
        Format::New => {
            if bytes.len() < 12 { return Ok(Header::Short) }
            let token = u32le(&bytes[..4]);
            if token != !u32le(&bytes[8..12]) { return Err(Error::Length) }
            let crc = u32le(&bytes[4..8]);
            if token != ESC {
                return Ok(Header::Ready { width: 12, len: u64::from(token), crc });
            }
            if bytes.len() < 28 { return Ok(Header::Short) }
            let len = u64le(&bytes[12..20]);
            if len != !u64le(&bytes[20..28]) { return Err(Error::Length) }
            if len < u64::from(ESC) { return Err(Error::NonCanonical) }
            Ok(Header::Ready { width: 28, len, crc })
        }
    }
}

fn append(format: Format, image: &mut Vec<u8>, payload: &[u8]) {
    image.extend(make_header(format, payload.len() as u64, crc32(payload)));
    image.extend(payload);
}

// Return the complete payloads and the last validated offset; errors never mutate input.
fn recover(bytes: &[u8]) -> Result<(Vec<&[u8]>, usize), Error> {
    let format = match bytes.get(..8) {
        Some(m) if m == V1 => Format::Old,
        Some(m) if m == F12 => Format::New,
        _ => return Err(Error::Magic),
    };
    let mut pos = 8;
    let mut values = Vec::new();
    while pos < bytes.len() {
        let Header::Ready { width, len, crc } = header(format, &bytes[pos..])? else { break };
        let start = pos + width;  // width has already been bounds-checked
        if len > (bytes.len() - start) as u64 { break }
        let end = start + usize::try_from(len).expect("bounded by available slice");
        let body = &bytes[start..end];
        if crc32(body) != crc { return Err(Error::Checksum) }
        values.push(body);
        pos = end;
    }
    Ok((values, pos))
}

fn fixture(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i.wrapping_mul(131).wrapping_add(71) & 255) as u8).collect()
}

fn main() {
    assert_eq!(crc32(b"123456789"), 0xcbf43926);
    let payloads: Vec<_> = [0, 1, 31, 32, 37, 64, 128, 255, 4096, 65536]
        .into_iter().map(fixture).collect();
    let mut cut_cases = 0;
    let mut bit_cases = 0;
    let mut cross_cases = 0;
    for (format, magic) in [(Format::Old, V1), (Format::New, F12)] {
        for &n in &[0usize, 1, 2, 7] {
            assert_eq!(recover(&magic[..n]), Err(Error::Magic));
        }
        for bit in 0..64 {
            let mut bad = magic.to_vec();
            bad[bit/8] ^= 1 << (bit%8);
            assert_eq!(recover(&bad), Err(Error::Magic));
        }
        let first = b"complete prior transaction";
        let mut base = magic.to_vec();
        append(format, &mut base, first);
        for body in &payloads {
            let mut image = base.clone();
            append(format, &mut image, body);
            let start = base.len();
            let all = recover(&image).unwrap();
            assert_eq!(all, (vec![&first[..], &body[..]], image.len()));
            // Every physical truncation for all sizes including 64 KiB.
            for end in start..image.len() {
                assert_eq!(recover(&image[..end]).unwrap(), (vec![&first[..]], start));
                cut_cases += 1;
            }
            if body.len() <= 255 {
                // Every single-bit change in the final complete header or payload.
                for i in start..image.len() {
                    for b in 0..8 {
                        image[i] ^= 1 << b;
                        assert!(recover(&image).is_err(), "{format:?} byte {i} bit {b}");
                        image[i] ^= 1 << b;
                        bit_cases += 1;
                    }
                }
            }
            // Boundaries survive two intact frames with any one damaged first txn payload.
            if !body.is_empty() {
                let mut image = magic.to_vec();
                append(format, &mut image, body);
                let end = image.len();
                append(format, &mut image, first);
                image[end-1] ^= 1;
                assert_eq!(recover(&image), Err(Error::Checksum));
                cross_cases += 1;
            }
        }
    }

    let ext_lengths = [u64::from(ESC), u64::from(ESC)+1, 1u64<<48, u64::MAX];
    let mut ext_cuts = 0;
    let mut ext_bits = 0;
    for n in ext_lengths {
        let h = make_header(Format::New, n, 0);
        assert_eq!(h.len(), 28);
        for end in 0..28 {
            assert_eq!(header(Format::New, &h[..end]), Ok(Header::Short));
            ext_cuts += 1;
        }
        assert_eq!(header(Format::New, &h), Ok(Header::Ready { width: 28, len: n, crc: 0 }));
        let mut image = F12.to_vec(); image.extend(&h);
        assert_eq!(recover(&image), Ok((vec![], 8)));  // do not allocate n
        for i in (0..4).chain(8..28) {
            for bit in 0..8 {
                let mut bad = h.clone(); bad[i] ^= 1 << bit;
                assert_eq!(header(Format::New, &bad), Err(Error::Length));
                ext_bits += 1;
            }
        }
        let mut bad = h.clone();
        bad[8] ^= 1;
        // Check short-header complement before looking for extension or remaining payload.
        assert_eq!(header(Format::New, &bad[..12]), Err(Error::Length));
    }

    let mut noncanonical = make_header(Format::New, u64::from(ESC), 0);
    for short in [0, 1, 37, u64::from(ESC)-1] {
        noncanonical[12..20].copy_from_slice(&short.to_le_bytes());
        noncanonical[20..28].copy_from_slice(&(!short).to_le_bytes());
        assert_eq!(header(Format::New, &noncanonical), Err(Error::NonCanonical));
    }
    assert_eq!(make_header(Format::New, u64::from(ESC)-1, 0).len(), 12);

    // Two corresponding length bits 64 bit positions apart can agree on a larger length.
    // EOF then gives the same bytes as an incomplete declared body. Old and new both discard.
    for (f,magic) in [(Format::Old, V1), (Format::New, F12)] {
        let mut image = magic.to_vec(); append(f, &mut image, b"x");
        image[8] ^= 2;
        image[16] ^= 2;
        assert_eq!(recover(&image), Ok((vec![], 8)));
    }
    println!("ordinary_lengths=10 max_length=65536 formats=2 magic_unknown_bits=128");
    println!("proper_tail_cuts={cut_cases} complete_single_bit_corruptions={bit_cases} damaged_middle_bodies={cross_cases}");
    println!("extended_lengths=4 extended_header_cuts={ext_cuts} extended_length_bit_errors={ext_bits} overlong_encodings=4");
    println!("coordinated_two_bit_false_short_witnesses=2 extended_payloads_materialized=0");
}
