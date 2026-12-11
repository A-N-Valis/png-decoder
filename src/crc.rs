pub fn make_crc_table() -> [u32; 256] {
    let mut table = [0; 256];

    for n in 0..256 {
        let mut c = n as u32;

        for _ in 0..8 {
            if c & 1 != 0 {
                c = 0xedb88320 ^ (c >> 1);
            } else {
                c = c >> 1;
            }
        }

        table[n] = c;
    }

    table
}

pub fn update_crc(crc: u32, crc_table: &[u32; 256], buf: &[u8]) -> u32 {
    let mut c = crc;

    for i in 0..buf.len() {
        c = crc_table[((c ^ (buf[i] as u32)) & 0xff) as usize] ^ (c >> 8);
    }

    return c;
}
