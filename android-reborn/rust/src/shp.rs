use crate::pal::Palette;

#[derive(Clone)]
pub struct ShpFrameInfo {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub flags: u32,
    pub data_offset: u32,
}

#[derive(Clone)]
pub struct ShpFile {
    pub full_width: u16,
    pub full_height: u16,
    pub frames: Vec<ShpFrameInfo>,
}

fn read_u16_le(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn read_u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

impl ShpFile {
    /// Parses a TS/RA2 SHP header and 24-byte frame table (verified on gi.shp).
    pub fn parse_header(raw: &[u8]) -> Result<Self, String> {
        if raw.len() < 8 {
            return Err("SHP file shorter than 8 bytes".to_string());
        }
        let zero = read_u16_le(raw, 0);
        let full_width = read_u16_le(raw, 2);
        let full_height = read_u16_le(raw, 4);
        let count = read_u16_le(raw, 6) as usize;
        if zero != 0 {
            return Err(format!("Unexpected SHP magic field: {zero}"));
        }
        let table_end = 8 + count * 24;
        if table_end > raw.len() {
            return Err("SHP frame table truncated".to_string());
        }

        let mut frames = Vec::with_capacity(count);
        for i in 0..count {
            let off = 8 + i * 24;
            frames.push(ShpFrameInfo {
                x: read_u16_le(raw, off),
                y: read_u16_le(raw, off + 2),
                width: read_u16_le(raw, off + 4),
                height: read_u16_le(raw, off + 6),
                flags: read_u32_le(raw, off + 8),
                data_offset: read_u32_le(raw, off + 20),
            });
        }

        Ok(Self {
            full_width,
            full_height,
            frames,
        })
    }

    /// Decodes a single SHP frame onto an RGBA8888 canvas of full_width x full_height.
    pub fn decode_frame_rgba(
        &self,
        raw: &[u8],
        frame_index: usize,
        pal: &Palette,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        let info = self
            .frames
            .get(frame_index)
            .ok_or_else(|| format!("Frame index {frame_index} out of range ({})", self.frames.len()))?;

        let fw = self.full_width.max(1) as usize;
        let fh = self.full_height.max(1) as usize;
        let mut rgba = vec![0u8; fw * fh * 4];

        let w = info.width as usize;
        let h = info.height as usize;
        if w == 0 || h == 0 || info.data_offset == 0 {
            return Ok((fw as u32, fh as u32, rgba));
        }

        let uses_rle = (info.flags & 0x02) != 0;
        let mut pos = info.data_offset as usize;

        for row in 0..h {
            let dst_y = info.y as usize + row;
            if dst_y >= fh {
                break;
            }

            if !uses_rle {
                if pos + w > raw.len() {
                    break;
                }
                for col in 0..w {
                    let idx = raw[pos + col];
                    if idx != 0 {
                        let dst_x = info.x as usize + col;
                        if dst_x < fw {
                            let c = pal.color(idx);
                            let out = (dst_y * fw + dst_x) * 4;
                            rgba[out] = c[0];
                            rgba[out + 1] = c[1];
                            rgba[out + 2] = c[2];
                            rgba[out + 3] = 255;
                        }
                    }
                }
                pos += w;
            } else {
                if pos + 2 > raw.len() {
                    break;
                }
                let row_len = read_u16_le(raw, pos) as usize;
                if row_len < 2 || pos + row_len > raw.len() {
                    break;
                }
                let mut cur = pos + 2;
                let row_end = pos + row_len;
                let mut col = 0usize;

                while cur < row_end && col < w {
                    let byte = raw[cur];
                    cur += 1;
                    if byte == 0 {
                        if cur >= row_end {
                            break;
                        }
                        let run = raw[cur] as usize;
                        cur += 1;
                        col = col.saturating_add(run);
                    } else {
                        let dst_x = info.x as usize + col;
                        if dst_x < fw {
                            let c = pal.color(byte);
                            let out = (dst_y * fw + dst_x) * 4;
                            rgba[out] = c[0];
                            rgba[out + 1] = c[1];
                            rgba[out + 2] = c[2];
                            rgba[out + 3] = 255;
                        }
                        col += 1;
                    }
                }
                pos = row_end;
            }
        }

        Ok((fw as u32, fh as u32, rgba))
    }
}
