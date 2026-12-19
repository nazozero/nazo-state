use super::crc64;

#[test]
fn redis_crc_matches_bitwise_definition_at_every_chunk_boundary() {
    fn scalar(bytes: &[u8]) -> u64 {
        let mut crc = 0;
        for &byte in bytes {
            crc ^= u64::from(byte);
            for _ in 0..8 {
                crc = (crc >> 1)
                    ^ if crc & 1 == 0 {
                        0
                    } else {
                        0x95AC_9329_AC4B_C9B5
                    };
            }
        }
        crc
    }
    assert_eq!(crc64(b"123456789"), 0xe9c6_d914_c4b8_d9ca);
    let bytes: Vec<_> = (0..65_544).map(|i| ((i * 17) ^ (i >> 3)) as u8).collect();
    for offset in 0..8 {
        for size in (0..80).chain([127, 128, 255, 256, 4095, 4096, 65_536]) {
            let input = &bytes[offset..offset + size];
            assert_eq!(crc64(input), scalar(input), "offset={offset} size={size}");
        }
    }
}
