use crate::pal::Palette;

pub const RA2_TILE_WIDTH: usize = 60;
pub const RA2_TILE_HEIGHT: usize = 30;
pub const RA2_TILE_DIAMOND_ROWS: usize = 29;
pub const RA2_TILE_DIAMOND_PIXELS: usize = 900;

#[derive(Clone)]
pub struct TmpTile {
    pub x_offset: i32,
    pub y_offset: i32,
    pub height: u8,
    pub terrain_type: u8,
    pub ramp_type: u8,
    pub radar_left: [u8; 3],
    pub radar_right: [u8; 3],
    /// 900 palette-indexed pixels for the 60x30 (29-row) isometric diamond.
    pub indices: Vec<u8>,
    /// Optional extra image block (buildings, cliffs, slopes, water edges).
    pub extra: Option<TmpExtra>,
}

#[derive(Clone)]
pub struct TmpExtra {
    pub x: i32,
    pub y: i32,
    pub width: usize,
    pub height: usize,
    pub indices: Vec<u8>,
}

#[derive(Clone)]
pub struct TmpFile {
    pub block_width: usize,
    pub block_height: usize,
    pub tile_width: usize,
    pub tile_height: usize,
    pub tiles: Vec<Option<TmpTile>>,
}

fn read_u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn read_i32_le(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

impl TmpFile {
    /// Parses a TS/RA2 isometric TMP file (verified byte-for-byte on clear01a.tem).
    pub fn from_bytes(raw: &[u8]) -> Result<Self, String> {
        if raw.len() < 16 {
            return Err("TMP file shorter than 16 bytes".to_string());
        }
        let block_width = read_u32_le(raw, 0) as usize;
        let block_height = read_u32_le(raw, 4) as usize;
        let tile_width = read_u32_le(raw, 8) as usize;
        let tile_height = read_u32_le(raw, 12) as usize;

        if block_width == 0 || block_height == 0 || block_width > 64 || block_height > 64 {
            return Err(format!("Invalid TMP block grid: {block_width}x{block_height}"));
        }

        let count = block_width * block_height;
        let table_end = 16 + count * 4;
        if table_end > raw.len() {
            return Err("TMP offset table exceeds file length".to_string());
        }

        let mut tiles = Vec::with_capacity(count);
        for i in 0..count {
            let off = read_u32_le(raw, 16 + i * 4) as usize;
            if off == 0 {
                tiles.push(None);
                continue;
            }
            if off + 52 > raw.len() {
                tiles.push(None);
                continue;
            }

            let x_offset = read_i32_le(raw, off);
            let y_offset = read_i32_le(raw, off + 4);
            let extra_off = read_u32_le(raw, off + 8) as usize;
            let extra_x = read_i32_le(raw, off + 20);
            let extra_y = read_i32_le(raw, off + 24);
            let extra_w = read_i32_le(raw, off + 28);
            let extra_h = read_i32_le(raw, off + 32);
            let flags = read_u32_le(raw, off + 36);
            let height = raw[off + 40];
            let terrain_type = raw[off + 41];
            let ramp_type = raw[off + 42];
            let radar_left = [raw[off + 43], raw[off + 44], raw[off + 45]];
            let radar_right = [raw[off + 46], raw[off + 47], raw[off + 48]];

            let pixel_count = (tile_width * tile_height) / 2;
            let pix_start = off + 52;
            if pix_start + pixel_count > raw.len() {
                tiles.push(None);
                continue;
            }
            let indices = raw[pix_start..pix_start + pixel_count].to_vec();

            let extra = if (flags & 0x01) != 0
                && extra_off > 0
                && extra_w > 0
                && extra_h > 0
                && extra_w <= 512
                && extra_h <= 512
            {
                let ew = extra_w as usize;
                let eh = extra_h as usize;
                let elen = ew * eh;
                if extra_off + elen <= raw.len() {
                    Some(TmpExtra {
                        x: extra_x,
                        y: extra_y,
                        width: ew,
                        height: eh,
                        indices: raw[extra_off..extra_off + elen].to_vec(),
                    })
                } else {
                    None
                }
            } else {
                None
            };

            tiles.push(Some(TmpTile {
                x_offset,
                y_offset,
                height,
                terrain_type,
                ramp_type,
                radar_left,
                radar_right,
                indices,
                extra,
            }));
        }

        Ok(Self {
            block_width,
            block_height,
            tile_width,
            tile_height,
            tiles,
        })
    }
}

/// Blits a single 60x30 (29-row, 900-pixel) diamond tile onto an RGBA canvas.
pub fn blit_tmp_tile(
    canvas: &mut [u8],
    canvas_w: usize,
    canvas_h: usize,
    tile: &TmpTile,
    pal: &Palette,
    dst_x: i32,
    dst_y: i32,
) {
    if tile.indices.len() == RA2_TILE_DIAMOND_PIXELS {
        let mut src_idx = 0usize;
        for row in 0..RA2_TILE_DIAMOND_ROWS {
            let row_w = if row <= 14 {
                (row + 1) * 4
            } else {
                (29 - row) * 4
            };
            let x_start = (RA2_TILE_WIDTH - row_w) / 2;
            let py = dst_y + row as i32;
            if py >= 0 && (py as usize) < canvas_h {
                let row_off = py as usize * canvas_w;
                for col in 0..row_w {
                    let color_idx = tile.indices[src_idx + col];
                    if color_idx != 0 {
                        let px = dst_x + (x_start + col) as i32;
                        if px >= 0 && (px as usize) < canvas_w {
                            let c = pal.color(color_idx);
                            let out = (row_off + px as usize) * 4;
                            canvas[out] = c[0];
                            canvas[out + 1] = c[1];
                            canvas[out + 2] = c[2];
                            canvas[out + 3] = 255;
                        }
                    }
                }
            }
            src_idx += row_w;
        }
    }

    if let Some(ref extra) = tile.extra {
        let ex0 = dst_x + (extra.x - tile.x_offset);
        let ey0 = dst_y + (extra.y - tile.y_offset);
        for row in 0..extra.height {
            let py = ey0 + row as i32;
            if py < 0 || (py as usize) >= canvas_h {
                continue;
            }
            let row_off = py as usize * canvas_w;
            let src_row = row * extra.width;
            for col in 0..extra.width {
                let color_idx = extra.indices[src_row + col];
                if color_idx != 0 {
                    let px = ex0 + col as i32;
                    if px >= 0 && (px as usize) < canvas_w {
                        let c = pal.color(color_idx);
                        let out = (row_off + px as usize) * 4;
                        canvas[out] = c[0];
                        canvas[out + 1] = c[1];
                        canvas[out + 2] = c[2];
                        canvas[out + 3] = 255;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_diamond_row_sum_is_900() {
        let sum: usize = (0..RA2_TILE_DIAMOND_ROWS)
            .map(|row| if row <= 14 { (row + 1) * 4 } else { (29 - row) * 4 })
            .sum();
        assert_eq!(sum, RA2_TILE_DIAMOND_PIXELS);
    }
}
