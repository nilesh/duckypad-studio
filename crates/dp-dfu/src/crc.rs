//! The CRC-32 of a DFU file suffix, as dfu-util computes it (`src/dfu_file.c`,
//! `crc32_byte` and `dfu_load_file`): reflected polynomial 0xEDB88320, start
//! value 0xFFFFFFFF, no final XOR, over every byte except the last four.

const TABLE: [u32; 256] = table();

#[allow(clippy::indexing_slicing)] // i < 256 in a const fn
const fn table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}

/// dfu-util's suffix CRC of `bytes`.
pub(crate) fn dfu_crc(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0xFFFF_FFFF, |c, &b| {
        // The index is masked to 0..=255.
        TABLE
            .get(((c ^ u32::from(b)) & 0xFF) as usize)
            .copied()
            .unwrap_or(0)
            ^ (c >> 8)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_dfu_util_table_and_check_value() {
        // First entries of dfu-util's `crc32_table`.
        assert_eq!(
            &TABLE[..4],
            &[0x0000_0000, 0x7707_3096, 0xEE0E_612C, 0x9909_51BA]
        );
        // Standard CRC-32 of "123456789" is 0xCBF43926; without the final XOR
        // it is its complement.
        assert_eq!(dfu_crc(b"123456789"), !0xCBF4_3926);
        assert_eq!(dfu_crc(b""), 0xFFFF_FFFF);
    }
}
