//! Clean-room sidebar Cameo icon decoder reading real 60x48 `.shp` icons from
//! `language.mix -> cameo.mix` using `ra2.mix -> cache.mix -> cameo.pal`.

use crate::map_renderer::find_file_ci;
use crate::mix::MixArchive;
use crate::pal::Palette;
use crate::shp::ShpFile;
use std::path::Path;

pub struct CameoImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Decodes a single sidebar cameo icon (`60x48` SHP) from `language.mix -> cameo.mix`.
pub fn decode_cameo_icon(asset_dir: &str, icon_name: &str) -> Result<CameoImage, String> {
    let root = Path::new(asset_dir);

    // 1. Load cameo.pal from ra2.mix -> cache.mix (fallback to unittem.pal if absent)
    let ra2_path = find_file_ci(root, "ra2.mix").ok_or("ra2.mix not found")?;
    let (mut ra2_file, ra2_mix) = MixArchive::open_file(&ra2_path)?;
    let cache_entry = ra2_mix
        .find_by_name("cache.mix")
        .ok_or("cache.mix not found inside ra2.mix")?;
    let cache_base = ra2_mix.body_offset + cache_entry.offset;
    let cache_mix = MixArchive::parse_from_reader(&mut ra2_file, cache_base, cache_entry.size)?;
    let pal_entry = cache_mix
        .find_by_name("cameo.pal")
        .or_else(|| cache_mix.find_by_name("unittem.pal"))
        .ok_or("cameo.pal not found inside cache.mix")?;
    let pal_raw = cache_mix.read_entry_bytes(&mut ra2_file, cache_base, pal_entry)?;
    let pal = Palette::from_bytes(&pal_raw)?;

    // 2. Load SHP from language.mix -> cameo.mix
    let lang_path = find_file_ci(root, "language.mix").ok_or("language.mix not found")?;
    let (mut lang_file, lang_mix) = MixArchive::open_file(&lang_path)?;
    let cameo_entry = lang_mix
        .find_by_name("cameo.mix")
        .ok_or("cameo.mix not found inside language.mix")?;
    let cameo_base = lang_mix.body_offset + cameo_entry.offset;
    let cameo_mix = MixArchive::parse_from_reader(&mut lang_file, cameo_base, cameo_entry.size)?;
    let shp_entry = cameo_mix
        .find_by_name(icon_name)
        .ok_or_else(|| format!("Cameo '{icon_name}' not found inside cameo.mix"))?;
    let shp_raw = cameo_mix.read_entry_bytes(&mut lang_file, cameo_base, shp_entry)?;

    let shp = ShpFile::parse_header(&shp_raw)?;
    let (w, h, rgba) = shp.decode_frame_rgba(&shp_raw, 0, &pal)?;
    Ok(CameoImage {
        width: w,
        height: h,
        rgba,
    })
}
