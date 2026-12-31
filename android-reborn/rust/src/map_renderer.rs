use crate::ini::parse_ini_sections;
use crate::lzo::decompress_format5_chunks;
use crate::mix::MixArchive;
use crate::pal::Palette;
use crate::shp::ShpFile;
use crate::tmp::{blit_tmp_tile, TmpFile, RA2_TILE_HEIGHT, RA2_TILE_WIDTH};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct MapMetadata {
    pub map_name: String,
    pub theater: String,
    pub map_size: String,
    pub local_size: String,
    pub cell_count: usize,
    pub waypoint_count: usize,
    pub structure_count: usize,
    pub unit_count: usize,
    pub infantry_count: usize,
    pub terrain_count: usize,
    pub rendered_width: u32,
    pub rendered_height: u32,
    pub tiles_loaded: usize,
    pub tiles_missing: usize,
}

pub struct RenderedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub metadata: MapMetadata,
}

pub struct SpriteImage {
    pub width: u32,
    pub height: u32,
    pub frame_count: u32,
    pub rgba: Vec<u8>,
}

struct IsoCell {
    rx: i32,
    ry: i32,
    tile_num: u32,
    sub_tile: u8,
    level: i32,
}

struct TheaterSpec {
    ini_name: &'static str,
    iso_mix_name: &'static str,
    pal_name: &'static str,
    ext: &'static str,
}

fn theater_spec(theater: &str) -> TheaterSpec {
    match theater.to_ascii_uppercase().as_str() {
        "SNOW" => TheaterSpec {
            ini_name: "snow.ini",
            iso_mix_name: "isosnow.mix",
            pal_name: "isosno.pal",
            ext: ".sno",
        },
        "URBAN" => TheaterSpec {
            ini_name: "urban.ini",
            iso_mix_name: "isourb.mix",
            pal_name: "isourb.pal",
            ext: ".urb",
        },
        _ => TheaterSpec {
            ini_name: "temperat.ini",
            iso_mix_name: "isotemp.mix",
            pal_name: "isotem.pal",
            ext: ".tem",
        },
    }
}

pub(crate) fn find_file_ci(dir: &Path, target: &str) -> Option<PathBuf> {
    let lower = target.to_ascii_lowercase();
    for entry in fs::read_dir(dir).ok()?.flatten() {
        if entry.file_name().to_string_lossy().to_ascii_lowercase() == lower {
            let p = entry.path();
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Builds global TileNum -> (base_name, local_1based_index) map from a theater INI.
fn build_tileset_table(theater_ini: &[u8]) -> Vec<(String, usize)> {
    let sections = parse_ini_sections(theater_ini);
    let mut table: Vec<(String, usize)> = Vec::new();
    for idx in 0..2000 {
        let key = format!("TileSet{idx:04}");
        let Some(lines) = sections.get(&key) else {
            break;
        };
        let mut filename = String::new();
        let mut tiles_in_set: usize = 0;
        for line in lines {
            if let Some((k, v)) = line.split_once('=') {
                let kl = k.trim().to_ascii_lowercase();
                let vv = v.trim();
                if kl == "filename" {
                    filename = vv.to_string();
                } else if kl == "tilesinset" {
                    tiles_in_set = vv.parse::<usize>().unwrap_or(0);
                }
            }
        }
        for local_i in 0..tiles_in_set {
            table.push((filename.clone(), local_i + 1));
        }
    }
    table
}

fn load_tmp_for_tile(
    file: &mut fs::File,
    iso_base: u64,
    iso_mix: &MixArchive,
    tileset: &[(String, usize)],
    ext: &str,
    tile_num: u32,
    cache: &mut HashMap<u32, Option<TmpFile>>,
) -> bool {
    if let Some(cached) = cache.get(&tile_num) {
        return cached.is_some();
    }

    let lookup_idx = if tile_num == 0xFFFF { 0usize } else { tile_num as usize };
    let candidates: Vec<String> = if let Some((base, num)) = tileset.get(lookup_idx) {
        let bl = base.to_ascii_lowercase();
        if bl == "clear" {
            vec![format!("clear01a{ext}"), format!("clear01{ext}")]
        } else {
            vec![
                format!("{bl}{num:02}{ext}"),
                format!("{bl}{num:02}a{ext}"),
                format!("{bl}0{num}{ext}"),
                format!("clear01a{ext}"),
            ]
        }
    } else {
        vec![format!("clear01a{ext}")]
    };

    for name in candidates {
        if let Some(entry) = iso_mix.find_by_name(&name) {
            if let Ok(raw) = iso_mix.read_entry_bytes(file, iso_base, entry) {
                if let Ok(tmp) = TmpFile::from_bytes(&raw) {
                    cache.insert(tile_num, Some(tmp));
                    return true;
                }
            }
        }
    }

    cache.insert(tile_num, None);
    false
}

fn draw_marker_diamond(
    canvas: &mut [u8],
    cw: usize,
    ch: usize,
    cx: i32,
    cy: i32,
    radius: i32,
    rgba: [u8; 4],
) {
    for dy in -radius..=radius {
        let span = radius - dy.abs();
        let py = cy + dy;
        if py < 0 || py as usize >= ch {
            continue;
        }
        let row_off = py as usize * cw;
        for dx in -span..=span {
            let px = cx + dx;
            if px < 0 || px as usize >= cw {
                continue;
            }
            let out = (row_off + px as usize) * 4;
            canvas[out] = rgba[0];
            canvas[out + 1] = rgba[1];
            canvas[out + 2] = rgba[2];
            canvas[out + 3] = rgba[3];
        }
    }
}

fn downsample_rgba(src: &[u8], sw: usize, sh: usize, max_w: usize) -> (u32, u32, Vec<u8>) {
    if sw <= max_w {
        return (sw as u32, sh as u32, src.to_vec());
    }
    let dw = max_w;
    let dh = ((sh as f64) * (max_w as f64 / sw as f64)).round().max(1.0) as usize;
    let mut dst = vec![0u8; dw * dh * 4];
    for y in 0..dh {
        let sy = (y * sh) / dh;
        for x in 0..dw {
            let sx = (x * sw) / dw;
            let si = (sy * sw + sx) * 4;
            let di = (y * dw + x) * 4;
            dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
    (dw as u32, dh as u32, dst)
}

fn parse_cell_coord(packed: i32) -> (i32, i32) {
    let ry = packed / 1000;
    let rx = packed % 1000;
    (rx, ry)
}

/// Renders an original RA2 map straight out of multi.mix + ra2.mix into an RGBA8888 buffer.
pub fn render_map(asset_dir: &str, map_name: &str, max_width: usize) -> Result<RenderedImage, String> {
    let root = Path::new(asset_dir);
    let multi_path = find_file_ci(root, "multi.mix")
        .ok_or_else(|| "multi.mix not found".to_string())?;
    let ra2_path = find_file_ci(root, "ra2.mix")
        .ok_or_else(|| "ra2.mix not found".to_string())?;

    // 1. Load .map INI text from multi.mix
    let (mut multi_file, multi_mix) = MixArchive::open_file(&multi_path)?;
    let map_entry = multi_mix
        .find_by_name(map_name)
        .ok_or_else(|| format!("Map '{map_name}' not found inside multi.mix"))?;
    let map_raw = multi_mix.read_entry_bytes(&mut multi_file, 0, map_entry)?;
    let sections = parse_ini_sections(&map_raw);

    let find_val = |sec: &str, key: &str| -> Option<String> {
        sections.get(sec).and_then(|lines| {
            lines.iter().find_map(|ln| {
                let (k, v) = ln.split_once('=')?;
                if k.trim().eq_ignore_ascii_case(key) {
                    Some(v.trim().to_string())
                } else {
                    None
                }
            })
        })
    };

    let theater = find_val("Map", "Theater").unwrap_or_else(|| "TEMPERATE".to_string());
    let map_size = find_val("Map", "Size").unwrap_or_default();
    let local_size = find_val("Map", "LocalSize").unwrap_or_default();
    let spec = theater_spec(&theater);

    // 2. Decode [IsoMapPack5] Base64 -> Format5 (LZO1X) chunks -> 11-byte isometric cells
    let iso_lines = sections
        .get("IsoMapPack5")
        .ok_or_else(|| "Map missing [IsoMapPack5] section".to_string())?;
    let mut b64 = String::with_capacity(iso_lines.len() * 64);
    for line in iso_lines {
        if let Some((_, val)) = line.split_once('=') {
            b64.push_str(val.trim());
        }
    }
    let packed = BASE64
        .decode(b64.as_bytes())
        .map_err(|e| format!("IsoMapPack5 Base64 decode failed: {e}"))?;
    let iso_raw = decompress_format5_chunks(&packed)?;

    let cell_count = iso_raw.len() / 11;
    let mut cells = Vec::with_capacity(cell_count);
    let mut min_x = i32::MAX;
    let mut max_x = i32::MIN;
    let mut min_y = i32::MAX;
    let mut max_y = i32::MIN;

    for i in 0..cell_count {
        let off = i * 11;
        let rx = i16::from_le_bytes([iso_raw[off], iso_raw[off + 1]]) as i32;
        let ry = i16::from_le_bytes([iso_raw[off + 2], iso_raw[off + 3]]) as i32;
        let tile_num = u32::from_le_bytes([
            iso_raw[off + 4],
            iso_raw[off + 5],
            iso_raw[off + 6],
            iso_raw[off + 7],
        ]);
        let sub_tile = iso_raw[off + 8];
        let level = iso_raw[off + 9] as i32;

        let sx = (rx - ry) * (RA2_TILE_WIDTH as i32 / 2);
        let sy = (rx + ry) * (RA2_TILE_HEIGHT as i32 / 2) - level * (RA2_TILE_HEIGHT as i32 / 2);
        min_x = min_x.min(sx);
        max_x = max_x.max(sx + RA2_TILE_WIDTH as i32);
        min_y = min_y.min(sy - 40);
        max_y = max_y.max(sy + RA2_TILE_HEIGHT as i32 + 16);

        cells.push(IsoCell {
            rx,
            ry,
            tile_num,
            sub_tile,
            level,
        });
    }

    if cells.is_empty() {
        return Err("Map contains zero isometric terrain cells".to_string());
    }

    // Sort back-to-front for proper isometric overlap.
    cells.sort_by_key(|c| (c.rx + c.ry, c.rx));

    // 3. Open ra2.mix -> cache.mix (palette), local.mix (theater INI), iso*.mix (TMP tiles)
    let (mut ra2_file, ra2_mix) = MixArchive::open_file(&ra2_path)?;

    let cache_entry = ra2_mix
        .find_by_name("cache.mix")
        .ok_or_else(|| "cache.mix not found inside ra2.mix".to_string())?;
    let cache_base = ra2_mix.body_offset + cache_entry.offset;
    let cache_mix = MixArchive::parse_from_reader(&mut ra2_file, cache_base, cache_entry.size)?;
    let pal_entry = cache_mix
        .find_by_name(spec.pal_name)
        .ok_or_else(|| format!("Palette {} not found in cache.mix", spec.pal_name))?;
    let pal_raw = cache_mix.read_entry_bytes(&mut ra2_file, cache_base, pal_entry)?;
    let pal = Palette::from_bytes(&pal_raw)?;

    let local_entry = ra2_mix
        .find_by_name("local.mix")
        .ok_or_else(|| "local.mix not found inside ra2.mix".to_string())?;
    let local_base = ra2_mix.body_offset + local_entry.offset;
    let local_mix = MixArchive::parse_from_reader(&mut ra2_file, local_base, local_entry.size)?;
    let ini_entry = local_mix
        .find_by_name(spec.ini_name)
        .ok_or_else(|| format!("Theater INI {} not found in local.mix", spec.ini_name))?;
    let ini_raw = local_mix.read_entry_bytes(&mut ra2_file, local_base, ini_entry)?;
    let tileset = build_tileset_table(&ini_raw);

    let iso_entry = ra2_mix
        .find_by_name(spec.iso_mix_name)
        .ok_or_else(|| format!("{} not found inside ra2.mix", spec.iso_mix_name))?;
    let iso_base = ra2_mix.body_offset + iso_entry.offset;
    let iso_mix = MixArchive::parse_from_reader(&mut ra2_file, iso_base, iso_entry.size)?;

    // 4. Render onto scaled working canvas directly to keep memory compact on Android
    let full_w = (max_x - min_x).max(1) as usize;
    let full_h = (max_y - min_y).max(1) as usize;
    // Cap full canvas at 4800px wide before final downsample
    let work_scale = if full_w > 4800 { 2usize } else { 1usize };
    let cw = (full_w + work_scale - 1) / work_scale;
    let ch = (full_h + work_scale - 1) / work_scale;

    let mut canvas = vec![0u8; cw * ch * 4];
    for chunk in canvas.chunks_exact_mut(4) {
        chunk[0] = 8;
        chunk[1] = 12;
        chunk[2] = 18;
        chunk[3] = 255;
    }

    let mut tmp_cache: HashMap<u32, Option<TmpFile>> = HashMap::new();
    let mut tiles_loaded = 0usize;
    let mut tiles_missing = 0usize;

    for cell in &cells {
        let sx = (cell.rx - cell.ry) * (RA2_TILE_WIDTH as i32 / 2) - min_x;
        let sy = (cell.rx + cell.ry) * (RA2_TILE_HEIGHT as i32 / 2)
            - cell.level * (RA2_TILE_HEIGHT as i32 / 2)
            - min_y;

        if work_scale == 1 {
            let loaded = load_tmp_for_tile(
                &mut ra2_file,
                iso_base,
                &iso_mix,
                &tileset,
                spec.ext,
                cell.tile_num,
                &mut tmp_cache,
            );
            if loaded {
                if let Some(Some(tmp)) = tmp_cache.get(&cell.tile_num) {
                    let sub_idx = (cell.sub_tile as usize).min(tmp.tiles.len().saturating_sub(1));
                    let tile_opt = tmp.tiles.get(sub_idx).and_then(|t| t.as_ref())
                        .or_else(|| tmp.tiles.iter().find_map(|t| t.as_ref()));
                    if let Some(tile) = tile_opt {
                        blit_tmp_tile(&mut canvas, cw, ch, tile, &pal, sx, sy);
                        tiles_loaded += 1;
                    } else {
                        tiles_missing += 1;
                    }
                }
            } else {
                tiles_missing += 1;
            }
        } else {
            // Fast 2x-scaled radar-accurate blit for very large 8-player maps
            let loaded = load_tmp_for_tile(
                &mut ra2_file,
                iso_base,
                &iso_mix,
                &tileset,
                spec.ext,
                cell.tile_num,
                &mut tmp_cache,
            );
            if loaded {
                if let Some(Some(tmp)) = tmp_cache.get(&cell.tile_num) {
                    let sub_idx = (cell.sub_tile as usize).min(tmp.tiles.len().saturating_sub(1));
                    let tile_opt = tmp.tiles.get(sub_idx).and_then(|t| t.as_ref())
                        .or_else(|| tmp.tiles.iter().find_map(|t| t.as_ref()));
                    if let Some(tile) = tile_opt {
                        let cx = (sx / work_scale as i32) + 15;
                        let cy = (sy / work_scale as i32) + 7;
                        draw_marker_diamond(
                            &mut canvas,
                            cw,
                            ch,
                            cx,
                            cy,
                            14,
                            [tile.radar_left[0], tile.radar_left[1], tile.radar_left[2], 255],
                        );
                        tiles_loaded += 1;
                    } else {
                        tiles_missing += 1;
                    }
                }
            } else {
                tiles_missing += 1;
            }
        }
    }

    // Build cell level lookup for overlays (waypoints, trees, structures)
    let level_map: HashMap<(i32, i32), i32> = cells.iter().map(|c| ((c.rx, c.ry), c.level)).collect();

    let project = |rx: i32, ry: i32| -> (i32, i32) {
        let lvl = *level_map.get(&(rx, ry)).unwrap_or(&4);
        let sx = (rx - ry) * (RA2_TILE_WIDTH as i32 / 2) - min_x + 30;
        let sy = (rx + ry) * (RA2_TILE_HEIGHT as i32 / 2)
            - lvl * (RA2_TILE_HEIGHT as i32 / 2)
            - min_y
            + 15;
        (sx / work_scale as i32, sy / work_scale as i32)
    };

    // Draw [Terrain] (trees/rocks) as subtle forest dots
    let terrain_lines = sections.get("Terrain").map(|v| v.as_slice()).unwrap_or(&[]);
    for ln in terrain_lines {
        if let Some((k, _)) = ln.split_once('=') {
            if let Ok(packed_coord) = k.trim().parse::<i32>() {
                let (rx, ry) = parse_cell_coord(packed_coord);
                let (px, py) = project(rx, ry);
                draw_marker_diamond(&mut canvas, cw, ch, px, py, 6, [44, 110, 48, 255]);
            }
        }
    }

    // Draw [Structures] as muted steel markers
    let struct_lines = sections.get("Structures").map(|v| v.as_slice()).unwrap_or(&[]);
    for ln in struct_lines {
        if let Some((_, v)) = ln.split_once('=') {
            let parts: Vec<&str> = v.split(',').collect();
            if parts.len() >= 5 {
                if let (Ok(rx), Ok(ry)) = (parts[3].trim().parse::<i32>(), parts[4].trim().parse::<i32>()) {
                    let (px, py) = project(rx, ry);
                    draw_marker_diamond(&mut canvas, cw, ch, px, py, 10, [196, 130, 62, 255]);
                }
            }
        }
    }

    // Draw starting [Waypoints] (0..7) as bright amber tactical beacons
    let wp_lines = sections.get("Waypoints").map(|v| v.as_slice()).unwrap_or(&[]);
    for ln in wp_lines {
        if let Some((k, v)) = ln.split_once('=') {
            if let (Ok(wp_id), Ok(packed_coord)) = (k.trim().parse::<i32>(), v.trim().parse::<i32>()) {
                if (0..8).contains(&wp_id) {
                    let (rx, ry) = parse_cell_coord(packed_coord);
                    let (px, py) = project(rx, ry);
                    draw_marker_diamond(&mut canvas, cw, ch, px, py, 22, [217, 155, 38, 255]);
                    draw_marker_diamond(&mut canvas, cw, ch, px, py, 14, [200, 62, 59, 255]);
                    draw_marker_diamond(&mut canvas, cw, ch, px, py, 6, [255, 244, 214, 255]);
                }
            }
        }
    }

    let (rw, rh, final_rgba) = downsample_rgba(&canvas, cw, ch, max_width.max(256));

    let metadata = MapMetadata {
        map_name: map_name.to_string(),
        theater,
        map_size,
        local_size,
        cell_count,
        waypoint_count: wp_lines.len(),
        structure_count: struct_lines.len(),
        unit_count: sections.get("Units").map(|v| v.len()).unwrap_or(0),
        infantry_count: sections.get("Infantry").map(|v| v.len()).unwrap_or(0),
        terrain_count: terrain_lines.len(),
        rendered_width: rw,
        rendered_height: rh,
        tiles_loaded,
        tiles_missing,
    };

    Ok(RenderedImage {
        width: rw,
        height: rh,
        rgba: final_rgba,
        metadata,
    })
}

/// Decodes a real SHP sprite frame directly from ra2.mix -> conquer.mix with cache.mix palette.
pub fn decode_sprite(
    asset_dir: &str,
    shp_name: &str,
    pal_name: &str,
    frame_index: usize,
) -> Result<SpriteImage, String> {
    let root = Path::new(asset_dir);
    let ra2_path = find_file_ci(root, "ra2.mix")
        .ok_or_else(|| "ra2.mix not found".to_string())?;
    let (mut ra2_file, ra2_mix) = MixArchive::open_file(&ra2_path)?;

    let cache_entry = ra2_mix
        .find_by_name("cache.mix")
        .ok_or_else(|| "cache.mix not found inside ra2.mix".to_string())?;
    let cache_base = ra2_mix.body_offset + cache_entry.offset;
    let cache_mix = MixArchive::parse_from_reader(&mut ra2_file, cache_base, cache_entry.size)?;
    let pal_entry = cache_mix
        .find_by_name(pal_name)
        .ok_or_else(|| format!("Palette '{pal_name}' not found inside cache.mix"))?;
    let pal_raw = cache_mix.read_entry_bytes(&mut ra2_file, cache_base, pal_entry)?;
    let pal = Palette::from_bytes(&pal_raw)?;

    let conq_entry = ra2_mix
        .find_by_name("conquer.mix")
        .ok_or_else(|| "conquer.mix not found inside ra2.mix".to_string())?;
    let conq_base = ra2_mix.body_offset + conq_entry.offset;
    let conq_mix = MixArchive::parse_from_reader(&mut ra2_file, conq_base, conq_entry.size)?;
    let shp_entry = conq_mix
        .find_by_name(shp_name)
        .ok_or_else(|| format!("Sprite '{shp_name}' not found inside conquer.mix"))?;
    let shp_raw = conq_mix.read_entry_bytes(&mut ra2_file, conq_base, shp_entry)?;

    let shp = ShpFile::parse_header(&shp_raw)?;
    let safe_idx = if shp.frames.is_empty() {
        0
    } else {
        frame_index % shp.frames.len()
    };
    let (w, h, rgba) = shp.decode_frame_rgba(&shp_raw, safe_idx, &pal)?;

    Ok(SpriteImage {
        width: w,
        height: h,
        frame_count: shp.frames.len() as u32,
        rgba,
    })
}
