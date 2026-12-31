/// Westwood 6-bit VGA palette (256 entries, 768 bytes) converted to 8-bit RGBA.
#[derive(Debug, Clone)]
pub struct Palette {
    pub rgba: [[u8; 4]; 256],
}

impl Palette {
    pub fn from_bytes(raw: &[u8]) -> Result<Self, String> {
        if raw.len() < 768 {
            return Err(format!("PAL file too short: {} bytes (expected 768)", raw.len()));
        }
        let mut rgba = [[0u8; 4]; 256];
        for i in 0..256 {
            let r6 = raw[i * 3] & 0x3F;
            let g6 = raw[i * 3 + 1] & 0x3F;
            let b6 = raw[i * 3 + 2] & 0x3F;
            let r = (r6 << 2) | (r6 >> 4);
            let g = (g6 << 2) | (g6 >> 4);
            let b = (b6 << 2) | (b6 >> 4);
            let a = if i == 0 { 0 } else { 255 };
            rgba[i] = [r, g, b, a];
        }
        Ok(Self { rgba })
    }

    #[inline]
    pub fn color(&self, index: u8) -> [u8; 4] {
        self.rgba[index as usize]
    }
}
