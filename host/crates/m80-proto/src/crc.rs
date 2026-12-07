//! CRC-16/CCITT-FALSE: poly 0x1021, init 0xFFFF, no reflection, xorout 0. Check value for
//! `"123456789"` is `0x29B1`.

const fn make_table() -> [u16; 256] {
    let mut table = [0u16; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = (i as u16) << 8;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

static TABLE: [u16; 256] = make_table();

/// Initial CRC register value.
pub const INIT: u16 = 0xFFFF;

/// Continues a CRC computation over `data` starting from register value `crc`.
pub fn update(mut crc: u16, data: &[u8]) -> u16 {
    for &b in data {
        crc = (crc << 8) ^ TABLE[(((crc >> 8) as u8) ^ b) as usize];
    }
    crc
}

/// CRC-16/CCITT-FALSE of `data`.
pub fn crc16(data: &[u8]) -> u16 {
    update(INIT, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Straight bitwise port of `crc16` in tools/m80link.py.
    fn reference(data: &[u8]) -> u16 {
        let mut crc: u32 = 0xFFFF;
        for &b in data {
            crc ^= (b as u32) << 8;
            for _ in 0..8 {
                crc = if crc & 0x8000 != 0 {
                    ((crc << 1) ^ 0x1021) & 0xFFFF
                } else {
                    (crc << 1) & 0xFFFF
                };
            }
        }
        crc as u16
    }

    #[test]
    fn check_value() {
        assert_eq!(crc16(b"123456789"), 0x29B1);
        assert_eq!(crc16(b""), 0xFFFF);
    }

    #[test]
    fn matches_bitwise_reference() {
        let data: alloc::vec::Vec<u8> = (0..=255u8).cycle().take(1000).collect();
        for n in [0, 1, 2, 7, 100, 999] {
            assert_eq!(crc16(&data[..n]), reference(&data[..n]));
        }
    }

    #[test]
    fn incremental_equals_one_shot() {
        let data = b"hello, mass80";
        assert_eq!(update(update(INIT, &data[..5]), &data[5..]), crc16(data));
    }
}
