//! Clean-room Westwood VXL (Voxel Section) & HVA (Hierarchical Voxel Animation)
//! decoder and Z-buffered isometric software renderer.
//!
//! Layout verified against Westwood's public Tiberian Sun / Red Alert 2 format:
//! - VXL header: 802 bytes ("Voxel Animation\0" + counts + body_size + remap + 768B 6-bit palette)
//! - Limb headers: limb_count * 28 bytes
//! - Body data: body_size bytes (span_start/end i32 arrays + RLE column spans)
//! - Limb tailers: tailer_count * 92 bytes (offsets, scale, 3x4 transform, bounds, dims, normal_type)
//! - HVA header: 24 bytes (16B name + u32 num_frames + u32 num_sections)
//! - HVA names: num_sections * 16 bytes
//! - HVA matrices: num_frames * num_sections * 48 bytes (12 row-major f32s)
//!
//! Surface shading uses clean-room 3D neighbor-gradient normals computed from the
//! occupancy volume itself (no proprietary normal tables embedded).

use crate::map_renderer::find_file_ci;
use crate::mix::MixArchive;
use crate::pal::Palette;
use serde::Serialize;
use std::f32::consts::PI;
use std::path::Path;

pub const VXL_HEADER_SIZE: usize = 802;
pub const VXL_LIMB_HEADER_SIZE: usize = 28;
pub const VXL_LIMB_TAILER_SIZE: usize = 92;
pub const HVA_HEADER_SIZE: usize = 24;

#[derive(Debug, Clone)]
pub struct Voxel {
    pub x: u8,
    pub y: u8,
    pub z: u8,
    pub color_index: u8,
    pub normal_index: u8,
}

#[derive(Debug, Clone)]
pub struct VxlLimb {
    pub name: String,
    pub limb_number: u32,
    pub scale: f32,
    pub transform: [f32; 12],
    pub min_bounds: [f32; 3],
    pub max_bounds: [f32; 3],
    pub size_x: u8,
    pub size_y: u8,
    pub size_z: u8,
    pub normal_type: u8,
    pub voxels: Vec<Voxel>,
}

#[derive(Debug, Clone)]
pub struct VxlFile {
    pub remap_start: u8,
    pub remap_end: u8,
    pub embedded_palette: Palette,
    pub limbs: Vec<VxlLimb>,
}

#[derive(Debug, Clone)]
pub struct HvaFile {
    pub name: String,
    pub num_frames: usize,
    pub num_sections: usize,
    pub section_names: Vec<String>,
    /// Stored as [frame][section] flattened: frame * num_sections + section.
    pub matrices: Vec<[f32; 12]>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VoxelMetadata {
    pub vxl_name: String,
    pub has_turret: bool,
    pub has_barrel: bool,
    pub has_hva: bool,
    pub limb_count: usize,
    pub total_voxels: usize,
    pub hva_frames: usize,
    pub normal_types: Vec<u8>,
    pub limb_names: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub body_facing: u32,
    pub turret_facing: u32,
}

pub struct VoxelRenderOutput {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub metadata: VoxelMetadata,
}

#[derive(Debug, Clone, Serialize)]
pub struct VoxelPresetInfo {
    pub id: String,
    pub label: String,
    pub vxl_name: String,
    pub has_turret: bool,
    pub has_barrel: bool,
    pub has_hva: bool,
    pub size_bytes: u32,
}

fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
    let slice = data.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_i32_le(data: &[u8], off: usize) -> Option<i32> {
    let slice = data.get(off..off.checked_add(4)?)?;
    Some(i32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_f32_le(data: &[u8], off: usize) -> Option<f32> {
    let slice = data.get(off..off.checked_add(4)?)?;
    Some(f32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_asciiz(slice: &[u8]) -> String {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).trim().to_string()
}

impl VxlFile {
    pub fn from_bytes(data: &[u8]) -> Result<Self, String> {
        if data.len() < VXL_HEADER_SIZE {
            return Err(format!(
                "VXL too small: {} bytes (expected >= {VXL_HEADER_SIZE})",
                data.len()
            ));
        }

        let magic = read_asciiz(&data[0..16]);
        if !magic.eq_ignore_ascii_case("Voxel Animation") {
            return Err(format!("Invalid VXL magic header: '{magic}'"));
        }

        let limb_count = read_u32_le(data, 20).ok_or("Truncated VXL header_count")? as usize;
        let tailer_count = read_u32_le(data, 24).ok_or("Truncated VXL tailer_count")? as usize;
        let body_size = read_u32_le(data, 28).ok_or("Truncated VXL body_size")? as usize;
        let remap_start = data[32];
        let remap_end = data[33];

        if limb_count == 0 || limb_count > 128 {
            return Err(format!("Unsupported VXL limb count: {limb_count}"));
        }
        if tailer_count < limb_count {
            return Err(format!(
                "VXL tailer_count ({tailer_count}) < limb_count ({limb_count})"
            ));
        }

        let embedded_palette = Palette::from_bytes(&data[34..802])?;

        let limb_headers_end = VXL_HEADER_SIZE
            .checked_add(limb_count.checked_mul(VXL_LIMB_HEADER_SIZE).ok_or("Overflow")?)
            .ok_or("Overflow")?;
        let body_end = limb_headers_end.checked_add(body_size).ok_or("Overflow")?;
        let tailers_end = body_end
            .checked_add(tailer_count.checked_mul(VXL_LIMB_TAILER_SIZE).ok_or("Overflow")?)
            .ok_or("Overflow")?;

        if data.len() < tailers_end {
            return Err(format!(
                "VXL truncated: {} bytes (expected >= {tailers_end})",
                data.len()
            ));
        }

        let body = &data[limb_headers_end..body_end];
        let mut limbs = Vec::with_capacity(limb_count);

        for i in 0..limb_count {
            let lh_off = VXL_HEADER_SIZE + i * VXL_LIMB_HEADER_SIZE;
            let name = read_asciiz(&data[lh_off..lh_off + 16]);
            let limb_number = read_u32_le(data, lh_off + 16).unwrap_or(i as u32);

            let lt_off = body_end + i * VXL_LIMB_TAILER_SIZE;
            let span_start_off = read_u32_le(data, lt_off).ok_or("Bad span_start_off")? as usize;
            let span_end_off = read_u32_le(data, lt_off + 4).ok_or("Bad span_end_off")? as usize;
            let span_data_off = read_u32_le(data, lt_off + 8).ok_or("Bad span_data_off")? as usize;
            let raw_scale = read_f32_le(data, lt_off + 12).unwrap_or(1.0);
            let scale = if raw_scale.is_finite() && raw_scale.abs() > 1e-6 {
                raw_scale
            } else {
                1.0
            };

            let mut transform = [0.0f32; 12];
            for m in 0..12 {
                let v = read_f32_le(data, lt_off + 16 + m * 4).unwrap_or(0.0);
                transform[m] = if v.is_finite() { v } else { 0.0 };
            }

            let min_bounds = [
                read_f32_le(data, lt_off + 64).unwrap_or(0.0),
                read_f32_le(data, lt_off + 68).unwrap_or(0.0),
                read_f32_le(data, lt_off + 72).unwrap_or(0.0),
            ];
            let max_bounds = [
                read_f32_le(data, lt_off + 76).unwrap_or(0.0),
                read_f32_le(data, lt_off + 80).unwrap_or(0.0),
                read_f32_le(data, lt_off + 84).unwrap_or(0.0),
            ];

            let size_x = data[lt_off + 88];
            let size_y = data[lt_off + 89];
            let size_z = data[lt_off + 90];
            let normal_type = data[lt_off + 91];

            let col_count = (size_x as usize).saturating_mul(size_y as usize);
            let table_bytes = col_count.checked_mul(4).ok_or("Column table overflow")?;
            if span_start_off.saturating_add(table_bytes) > body.len()
                || span_end_off.saturating_add(table_bytes) > body.len()
                || span_data_off > body.len()
            {
                return Err(format!("VXL limb '{name}' span offsets out of bounds"));
            }

            let mut voxels = Vec::new();
            let sx = size_x as usize;
            let sy = size_y as usize;
            let sz = size_z as usize;

            for y in 0..sy {
                for x in 0..sx {
                    let col_idx = y * sx + x;
                    let rel_start = read_i32_le(body, span_start_off + col_idx * 4).unwrap_or(-1);
                    let rel_end = read_i32_le(body, span_end_off + col_idx * 4).unwrap_or(-1);
                    if rel_start < 0 || rel_end < 0 || rel_end < rel_start {
                        continue;
                    }

                    let mut pos = match span_data_off.checked_add(rel_start as usize) {
                        Some(p) => p,
                        None => continue,
                    };
                    let end_pos = span_data_off
                        .saturating_add(rel_end as usize)
                        .saturating_add(1)
                        .min(body.len());

                    let mut z = 0usize;
                    while z < sz && pos < end_pos {
                        let skip = body[pos] as usize;
                        pos += 1;
                        z = z.saturating_add(skip);
                        if z >= sz || pos >= end_pos {
                            break;
                        }

                        let count = body[pos] as usize;
                        pos += 1;
                        if count == 0 {
                            continue;
                        }

                        let needed = count.saturating_mul(2);
                        if pos.saturating_add(needed) > body.len() {
                            break;
                        }

                        for _ in 0..count {
                            if z >= sz {
                                break;
                            }
                            let color_index = body[pos];
                            let normal_index = body[pos + 1];
                            pos += 2;
                            voxels.push(Voxel {
                                x: x as u8,
                                y: y as u8,
                                z: z as u8,
                                color_index,
                                normal_index,
                            });
                            z += 1;
                        }

                        // Trailing repeat count byte for reverse scanning
                        if pos < body.len() {
                            pos += 1;
                        }
                    }
                }
            }

            limbs.push(VxlLimb {
                name,
                limb_number,
                scale,
                transform,
                min_bounds,
                max_bounds,
                size_x,
                size_y,
                size_z,
                normal_type,
                voxels,
            });
        }

        Ok(Self {
            remap_start,
            remap_end,
            embedded_palette,
            limbs,
        })
    }

    pub fn total_voxels(&self) -> usize {
        self.limbs.iter().map(|l| l.voxels.len()).sum()
    }
}

impl HvaFile {
    pub fn from_bytes(data: &[u8]) -> Result<Self, String> {
        if data.len() < HVA_HEADER_SIZE {
            return Err("HVA file too small".to_string());
        }

        let name = read_asciiz(&data[0..16]);
        let num_frames = read_u32_le(data, 16).ok_or("Missing HVA num_frames")? as usize;
        let num_sections = read_u32_le(data, 20).ok_or("Missing HVA num_sections")? as usize;

        if num_sections > 128 || num_frames > 4096 {
            return Err(format!(
                "Unsupported HVA dimensions: frames={num_frames}, sections={num_sections}"
            ));
        }

        let names_end = HVA_HEADER_SIZE
            .checked_add(num_sections.checked_mul(16).ok_or("Overflow")?)
            .ok_or("Overflow")?;
        let total_matrices = num_frames.checked_mul(num_sections).ok_or("Overflow")?;
        let matrices_end = names_end
            .checked_add(total_matrices.checked_mul(48).ok_or("Overflow")?)
            .ok_or("Overflow")?;

        if data.len() < matrices_end {
            return Err(format!(
                "HVA truncated: {} bytes (expected >= {matrices_end})",
                data.len()
            ));
        }

        let mut section_names = Vec::with_capacity(num_sections);
        for s in 0..num_sections {
            let off = HVA_HEADER_SIZE + s * 16;
            section_names.push(read_asciiz(&data[off..off + 16]));
        }

        let mut matrices = Vec::with_capacity(total_matrices);
        for idx in 0..total_matrices {
            let off = names_end + idx * 48;
            let mut m = [0.0f32; 12];
            for k in 0..12 {
                let v = read_f32_le(data, off + k * 4).unwrap_or(0.0);
                m[k] = if v.is_finite() { v } else { 0.0 };
            }
            matrices.push(m);
        }

        Ok(Self {
            name,
            num_frames,
            num_sections,
            section_names,
            matrices,
        })
    }

    pub fn matrix_for(&self, frame: usize, section: usize) -> Option<[f32; 12]> {
        if self.num_frames == 0 || self.num_sections == 0 {
            return None;
        }
        let f = frame % self.num_frames;
        let s = section.min(self.num_sections - 1);
        self.matrices.get(f * self.num_sections + s).copied()
    }
}

/// Applies a 3x4 row-major affine matrix to a 3D point.
#[inline]
fn mul_mat3x4_point(m: &[f32; 12], p: [f32; 3]) -> [f32; 3] {
    [
        m[0] * p[0] + m[1] * p[1] + m[2] * p[2] + m[3],
        m[4] * p[0] + m[5] * p[1] + m[6] * p[2] + m[7],
        m[8] * p[0] + m[9] * p[1] + m[10] * p[2] + m[11],
    ]
}

/// Applies only the 3x3 linear part of a 3x4 matrix to a direction normal.
#[inline]
fn mul_mat3x4_dir(m: &[f32; 12], n: [f32; 3]) -> [f32; 3] {
    [
        m[0] * n[0] + m[1] * n[1] + m[2] * n[2],
        m[4] * n[0] + m[5] * n[1] + m[6] * n[2],
        m[8] * n[0] + m[9] * n[1] + m[10] * n[2],
    ]
}

/// Returns base RGB for Westwood house-color remap band (indices 16..=31).
fn house_color_rgb(name: &str) -> [u8; 3] {
    match name.to_ascii_lowercase().as_str() {
        "allies" | "blue" => [54, 126, 232],
        "soviet" | "red" => [214, 48, 44],
        "gold" | "neutral" => [230, 178, 44],
        "green" | "libya" => [62, 186, 78],
        "purple" | "yuri" => [164, 72, 214],
        "cyan" | "korea" => [48, 198, 212],
        "orange" | "iraq" => [232, 122, 34],
        "pink" | "cuba" => [226, 86, 152],
        _ => [54, 126, 232],
    }
}

/// Remaps Westwood palette indices 16..=31 smoothly using the index brightness ramp.
fn lookup_remapped_color(
    pal: &Palette,
    idx: u8,
    remap_start: u8,
    remap_end: u8,
    house_rgb: [u8; 3],
) -> [u8; 3] {
    let rs = if remap_start < remap_end { remap_start } else { 16 };
    let re = if remap_start < remap_end { remap_end } else { 31 };

    if idx >= rs && idx <= re {
        let span = (re - rs).max(1) as f32;
        let t = (idx - rs) as f32 / span;
        // Index rs is brightest team tint, re is darkest shadow tint.
        let gain = 1.18 - t * 0.88;
        let lift = (1.0 - t) * 28.0;
        return [
            (house_rgb[0] as f32 * gain + lift).clamp(0.0, 255.0) as u8,
            (house_rgb[1] as f32 * gain + lift).clamp(0.0, 255.0) as u8,
            (house_rgb[2] as f32 * gain + lift).clamp(0.0, 255.0) as u8,
        ];
    }

    let rgba = pal.color(idx);
    [rgba[0], rgba[1], rgba[2]]
}

struct WorldVoxel {
    pos: [f32; 3],
    normal: [f32; 3],
    rgb: [u8; 3],
    size_hint: f32,
}

/// Computes clean-room surface normals from a limb's voxel occupancy grid and emits
/// transformed points in model space.
fn emit_limb_voxels(
    limb: &VxlLimb,
    hva_mat: Option<[f32; 12]>,
    pal: &Palette,
    remap_start: u8,
    remap_end: u8,
    house_rgb: [u8; 3],
    yaw_rad: f32,
    extra_z_offset: f32,
    out: &mut Vec<WorldVoxel>,
) {
    let sx = limb.size_x as usize;
    let sy = limb.size_y as usize;
    let sz = limb.size_z as usize;
    if sx == 0 || sy == 0 || sz == 0 || limb.voxels.is_empty() {
        return;
    }

    // Compact occupancy bitgrid (u8: 0 empty, 1 occupied) for neighbor-gradient normals.
    let total_cells = sx * sy * sz;
    let mut occ = vec![0u8; total_cells];
    let idx3 = |x: usize, y: usize, z: usize| -> usize { (z * sy + y) * sx + x };

    for v in &limb.voxels {
        occ[idx3(v.x as usize, v.y as usize, v.z as usize)] = 1;
    }

    let occupied = |x: isize, y: isize, z: isize| -> f32 {
        if x < 0 || y < 0 || z < 0 || x >= sx as isize || y >= sy as isize || z >= sz as isize {
            0.0
        } else {
            occ[idx3(x as usize, y as usize, z as usize)] as f32
        }
    };

    let min_b = limb.min_bounds;
    let max_b = limb.max_bounds;
    let dx = if (max_b[0] - min_b[0]).abs() > 0.01 {
        (max_b[0] - min_b[0]) / sx as f32
    } else {
        1.0
    };
    let dy = if (max_b[1] - min_b[1]).abs() > 0.01 {
        (max_b[1] - min_b[1]) / sy as f32
    } else {
        1.0
    };
    let dz = if (max_b[2] - min_b[2]).abs() > 0.01 {
        (max_b[2] - min_b[2]) / sz as f32
    } else {
        1.0
    };

    // Combine HVA matrix (translation scaled by limb.scale) with model-space yaw rotation.
    let cos_y = yaw_rad.cos();
    let sin_y = yaw_rad.sin();

    let mat = hva_mat.unwrap_or([
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
    ]);
    let tx = mat[3] * limb.scale;
    let ty = mat[7] * limb.scale;
    let tz = mat[11] * limb.scale;
    let effective_mat = [
        mat[0], mat[1], mat[2], tx,
        mat[4], mat[5], mat[6], ty,
        mat[8], mat[9], mat[10], tz,
    ];

    for v in &limb.voxels {
        let vx = v.x as isize;
        let vy = v.y as isize;
        let vz = v.z as isize;

        // Skip completely buried interior voxels to boost render speed and clarity.
        if occupied(vx - 1, vy, vz) > 0.0
            && occupied(vx + 1, vy, vz) > 0.0
            && occupied(vx, vy - 1, vz) > 0.0
            && occupied(vx, vy + 1, vz) > 0.0
            && occupied(vx, vy, vz - 1) > 0.0
            && occupied(vx, vy, vz + 1) > 0.0
        {
            continue;
        }

        // Local surface normal points away from occupied neighbors.
        let mut nx = occupied(vx - 1, vy, vz) - occupied(vx + 1, vy, vz);
        let mut ny = occupied(vx, vy - 1, vz) - occupied(vx, vy + 1, vz);
        let mut nz = occupied(vx, vy, vz - 1) - occupied(vx, vy, vz + 1);
        let nlen = (nx * nx + ny * ny + nz * nz).sqrt();
        if nlen > 1e-4 {
            nx /= nlen;
            ny /= nlen;
            nz /= nlen;
        } else {
            nx = 0.0;
            ny = 0.0;
            nz = 1.0;
        }

        let local_p = [
            min_b[0] + (v.x as f32 + 0.5) * dx,
            min_b[1] + (v.y as f32 + 0.5) * dy,
            min_b[2] + (v.z as f32 + 0.5) * dz,
        ];

        let tp = mul_mat3x4_point(&effective_mat, local_p);
        let tn = mul_mat3x4_dir(&effective_mat, [nx, ny, nz]);

        // Rotate around Z axis (RA2 world up = +Z)
        let rx = tp[0] * cos_y - tp[1] * sin_y;
        let ry = tp[0] * sin_y + tp[1] * cos_y;
        let rz = tp[2] + extra_z_offset;

        let rnx = tn[0] * cos_y - tn[1] * sin_y;
        let rny = tn[0] * sin_y + tn[1] * cos_y;
        let rnz = tn[2];

        let rgb = lookup_remapped_color(pal, v.color_index, remap_start, remap_end, house_rgb);
        out.push(WorldVoxel {
            pos: [rx, ry, rz],
            normal: [rnx, rny, rnz],
            rgb,
            size_hint: dx.max(dy).max(dz),
        });
    }
}

/// Renders a composite voxel vehicle (hull + optional turret + optional barrel)
/// using RA2's 32 discrete facings, house-color remap, and orthographic isometric projection.
pub fn render_voxel_buffers(
    hull_vxl: &VxlFile,
    hull_hva: Option<&HvaFile>,
    turret_vxl: Option<&VxlFile>,
    turret_hva: Option<&HvaFile>,
    barrel_vxl: Option<&VxlFile>,
    barrel_hva: Option<&HvaFile>,
    pal: &Palette,
    canvas_w: u32,
    canvas_h: u32,
    body_facing: u32,
    turret_facing: u32,
    house_name: &str,
    zoom: f32,
) -> Vec<u8> {
    let cw = canvas_w.max(64) as usize;
    let ch = canvas_h.max(64) as usize;
    let mut rgba = vec![0u8; cw * ch * 4];
    let mut zbuf = vec![f32::NEG_INFINITY; cw * ch];

    let house_rgb = house_color_rgb(house_name);
    let body_idx = body_facing % 32;
    let tur_idx = turret_facing % 32;
    let body_yaw = (body_idx as f32 / 32.0) * 2.0 * PI;
    let tur_yaw = (tur_idx as f32 / 32.0) * 2.0 * PI;

    let mut world_voxels: Vec<WorldVoxel> = Vec::with_capacity(hull_vxl.total_voxels());
    for (i, limb) in hull_vxl.limbs.iter().enumerate() {
        let mat = hull_hva.and_then(|h| h.matrix_for(0, i));
        emit_limb_voxels(
            limb,
            mat,
            pal,
            hull_vxl.remap_start,
            hull_vxl.remap_end,
            house_rgb,
            body_yaw,
            0.0,
            &mut world_voxels,
        );
    }

    let hull_max_z = hull_vxl
        .limbs
        .iter()
        .map(|l| l.max_bounds[2])
        .fold(0.0f32, f32::max);

    if let Some(tur) = turret_vxl {
        // Place turret slightly above mid-hull if turret bounds start at 0
        let tur_z_off = hull_max_z * 0.42;
        for (i, limb) in tur.limbs.iter().enumerate() {
            let mat = turret_hva.and_then(|h| h.matrix_for(0, i));
            emit_limb_voxels(
                limb,
                mat,
                pal,
                tur.remap_start,
                tur.remap_end,
                house_rgb,
                tur_yaw,
                tur_z_off,
                &mut world_voxels,
            );
        }
        if let Some(barl) = barrel_vxl {
            for (i, limb) in barl.limbs.iter().enumerate() {
                let mat = barrel_hva.and_then(|h| h.matrix_for(0, i));
                emit_limb_voxels(
                    limb,
                    mat,
                    pal,
                    barl.remap_start,
                    barl.remap_end,
                    house_rgb,
                    tur_yaw,
                    tur_z_off,
                    &mut world_voxels,
                );
            }
        }
    }

    if world_voxels.is_empty() {
        return rgba;
    }

    // Compute camera scale automatically from bounding sphere so every vehicle fills the viewport nicely.
    let max_extent = world_voxels
        .iter()
        .map(|v| (v.pos[0] * v.pos[0] + v.pos[1] * v.pos[1] + v.pos[2] * v.pos[2]).sqrt())
        .fold(1.0f32, f32::max);

    let safe_zoom = zoom.clamp(0.4, 4.0);
    let px_per_unit = (cw.min(ch) as f32 * 0.34 / max_extent) * safe_zoom;

    // Classic RA2 orthographic isometric projection (~30° pitch, 45° azimuth)
    let sin_az = (PI / 4.0).sin();
    let cos_az = (PI / 4.0).cos();
    let pitch = 30.0_f32.to_radians();
    let sin_p = pitch.sin();
    let cos_p = pitch.cos();

    // Subtle ground contact shadow ellipse
    let cx = cw as f32 * 0.5;
    let cy = ch as f32 * 0.58;
    let sh_rx = cw as f32 * 0.24 * safe_zoom.min(1.8);
    let sh_ry = sh_rx * 0.5;
    let y0 = (cy - sh_ry).floor().max(0.0) as usize;
    let y1 = (cy + sh_ry).ceil().min(ch as f32 - 1.0) as usize;
    let x0 = (cx - sh_rx).floor().max(0.0) as usize;
    let x1 = (cx + sh_rx).ceil().min(cw as f32 - 1.0) as usize;
    for py in y0..=y1 {
        for px in x0..=x1 {
            let nx = (px as f32 - cx) / sh_rx.max(1.0);
            let ny = (py as f32 - cy) / sh_ry.max(1.0);
            let d2 = nx * nx + ny * ny;
            if d2 <= 1.0 {
                let alpha = ((1.0 - d2) * 110.0) as u8;
                let i = (py * cw + px) * 4;
                rgba[i] = 0;
                rgba[i + 1] = 0;
                rgba[i + 2] = 0;
                rgba[i + 3] = rgba[i + 3].max(alpha);
            }
        }
    }

    // Directional warm sunlight (upper-left-front, matching classic RA2)
    let light = [-0.45_f32, -0.55_f32, 0.70_f32];
    let lnorm = (light[0] * light[0] + light[1] * light[1] + light[2] * light[2]).sqrt();
    let lx = light[0] / lnorm;
    let ly = light[1] / lnorm;
    let lz = light[2] / lnorm;

    for v in &world_voxels {
        let xr = v.pos[0] * cos_az - v.pos[1] * sin_az;
        let yr = v.pos[0] * sin_az + v.pos[1] * cos_az;

        let sx = cx + xr * px_per_unit;
        let sy = cy + (yr * sin_p - v.pos[2] * cos_p) * px_per_unit;
        let depth = yr * cos_p + v.pos[2] * sin_p;

        // Splat radius proportional to voxel world step so silhouettes are completely solid.
        let splat = ((v.size_hint * px_per_unit * 0.78).round() as isize).clamp(1, 5);

        let ndl = (v.normal[0] * lx + v.normal[1] * ly + v.normal[2] * lz).max(0.0);
        let intensity = 0.42 + 0.72 * ndl;
        let r = (v.rgb[0] as f32 * intensity).clamp(0.0, 255.0) as u8;
        let g = (v.rgb[1] as f32 * intensity).clamp(0.0, 255.0) as u8;
        let b = (v.rgb[2] as f32 * intensity).clamp(0.0, 255.0) as u8;

        let ix = sx.round() as isize;
        let iy = sy.round() as isize;
        for dy in -splat..=splat {
            let py = iy + dy;
            if py < 0 || py >= ch as isize {
                continue;
            }
            for dx in -splat..=splat {
                let px = ix + dx;
                if px < 0 || px >= cw as isize {
                    continue;
                }
                let p_idx = py as usize * cw + px as usize;
                if depth >= zbuf[p_idx] {
                    zbuf[p_idx] = depth;
                    let out = p_idx * 4;
                    rgba[out] = r;
                    rgba[out + 1] = g;
                    rgba[out + 2] = b;
                    rgba[out + 3] = 255;
                }
            }
        }
    }

    rgba
}

/// Curated classic Red Alert 2 vehicle presets verified against conquer.mix.
const VEHICLE_PRESETS: &[(&str, &str, &str)] = &[
    ("mtnk", "Grizzly Battle Tank", "mtnk.vxl"),
    ("htnk", "Rhino Heavy Tank", "htnk.vxl"),
    ("apoc", "Apocalypse Tank", "apoc.vxl"),
    ("harv", "Chrono Miner", "harv.vxl"),
    ("hmin", "War Miner", "hmin.vxl"),
    ("fv", "IFV (Multipurpose)", "fv.vxl"),
    ("sref", "Prism Tank", "sref.vxl"),
    ("mgtk", "Mirage Tank", "mgtk.vxl"),
    ("ttnk", "Tesla Tank", "ttnk.vxl"),
    ("v3", "V3 Rocket Launcher", "v3.vxl"),
    ("mcv", "Allied MCV", "mcv.vxl"),
    ("smcv", "Soviet MCV", "smcv.vxl"),
    ("zep", "Kirov Airship", "zep.vxl"),
    ("orbe", "Harrier Jet", "orbe.vxl"),
    ("shad", "NightHawk", "shad.vxl"),
    ("bsub", "Typhoon Sub", "bsub.vxl"),
    ("dest", "Destroyer", "dest.vxl"),
    ("aegis", "Aegis Cruiser", "aegis.vxl"),
    ("dred", "Dreadnought", "dred.vxl"),
];

pub fn list_available_voxels(asset_dir: &str) -> Result<Vec<VoxelPresetInfo>, String> {
    let root = Path::new(asset_dir);
    let ra2_path = find_file_ci(root, "ra2.mix").ok_or("ra2.mix not found")?;
    let (mut ra2_file, ra2_mix) = MixArchive::open_file(&ra2_path)?;
    let conq_entry = ra2_mix
        .find_by_name("conquer.mix")
        .ok_or("conquer.mix not found inside ra2.mix")?;
    let conq_base = ra2_mix.body_offset + conq_entry.offset;
    let conq_mix = MixArchive::parse_from_reader(&mut ra2_file, conq_base, conq_entry.size)?;

    let mut out = Vec::new();
    for &(id, label, vxl_name) in VEHICLE_PRESETS {
        if let Some(entry) = conq_mix.find_by_name(vxl_name) {
            let has_turret = conq_mix.find_by_name(&format!("{id}tur.vxl")).is_some();
            let has_barrel = conq_mix.find_by_name(&format!("{id}barl.vxl")).is_some();
            let has_hva = conq_mix.find_by_name(&format!("{id}.hva")).is_some();
            out.push(VoxelPresetInfo {
                id: id.to_string(),
                label: label.to_string(),
                vxl_name: vxl_name.to_string(),
                has_turret,
                has_barrel,
                has_hva,
                size_bytes: entry.size as u32,
            });
        }
    }
    Ok(out)
}

/// Loads and renders a real vehicle VXL (+ turret + barrel + HVA) from ra2.mix -> conquer.mix.
pub fn render_voxel_from_assets(
    asset_dir: &str,
    vxl_name: &str,
    pal_name: &str,
    body_facing: u32,
    turret_facing: u32,
    house_name: &str,
    zoom: f32,
    width: u32,
    height: u32,
) -> Result<VoxelRenderOutput, String> {
    let root = Path::new(asset_dir);
    let ra2_path = find_file_ci(root, "ra2.mix").ok_or("ra2.mix not found")?;
    let (mut ra2_file, ra2_mix) = MixArchive::open_file(&ra2_path)?;

    let cache_entry = ra2_mix
        .find_by_name("cache.mix")
        .ok_or("cache.mix not found inside ra2.mix")?;
    let cache_base = ra2_mix.body_offset + cache_entry.offset;
    let cache_mix = MixArchive::parse_from_reader(&mut ra2_file, cache_base, cache_entry.size)?;
    let pal_entry = cache_mix
        .find_by_name(pal_name)
        .ok_or_else(|| format!("Palette '{pal_name}' not found inside cache.mix"))?;
    let pal_raw = cache_mix.read_entry_bytes(&mut ra2_file, cache_base, pal_entry)?;
    let pal = Palette::from_bytes(&pal_raw)?;

    let conq_entry = ra2_mix
        .find_by_name("conquer.mix")
        .ok_or("conquer.mix not found inside ra2.mix")?;
    let conq_base = ra2_mix.body_offset + conq_entry.offset;
    let conq_mix = MixArchive::parse_from_reader(&mut ra2_file, conq_base, conq_entry.size)?;

    let hull_entry = conq_mix
        .find_by_name(vxl_name)
        .ok_or_else(|| format!("Voxel '{vxl_name}' not found inside conquer.mix"))?;
    let hull_raw = conq_mix.read_entry_bytes(&mut ra2_file, conq_base, hull_entry)?;
    let hull_vxl = VxlFile::from_bytes(&hull_raw)?;

    let stem = vxl_name
        .to_ascii_lowercase()
        .strip_suffix(".vxl")
        .unwrap_or(vxl_name)
        .to_string();

    let load_opt_vxl = |file: &mut std::fs::File, name: &str| -> Option<VxlFile> {
        let e = conq_mix.find_by_name(name)?;
        let raw = conq_mix.read_entry_bytes(file, conq_base, e).ok()?;
        VxlFile::from_bytes(&raw).ok()
    };
    let load_opt_hva = |file: &mut std::fs::File, name: &str| -> Option<HvaFile> {
        let e = conq_mix.find_by_name(name)?;
        let raw = conq_mix.read_entry_bytes(file, conq_base, e).ok()?;
        HvaFile::from_bytes(&raw).ok()
    };

    let hull_hva = load_opt_hva(&mut ra2_file, &format!("{stem}.hva"));
    let turret_vxl = load_opt_vxl(&mut ra2_file, &format!("{stem}tur.vxl"));
    let turret_hva = load_opt_hva(&mut ra2_file, &format!("{stem}tur.hva"));
    let barrel_vxl = load_opt_vxl(&mut ra2_file, &format!("{stem}barl.vxl"));
    let barrel_hva = load_opt_hva(&mut ra2_file, &format!("{stem}barl.hva"));

    let cw = width.clamp(128, 768);
    let ch = height.clamp(128, 768);
    let rgba = render_voxel_buffers(
        &hull_vxl,
        hull_hva.as_ref(),
        turret_vxl.as_ref(),
        turret_hva.as_ref(),
        barrel_vxl.as_ref(),
        barrel_hva.as_ref(),
        &pal,
        cw,
        ch,
        body_facing,
        turret_facing,
        house_name,
        zoom,
    );

    let mut limb_names: Vec<String> = hull_vxl.limbs.iter().map(|l| l.name.clone()).collect();
    let mut normal_types: Vec<u8> = hull_vxl.limbs.iter().map(|l| l.normal_type).collect();
    let mut total_voxels = hull_vxl.total_voxels();
    if let Some(ref t) = turret_vxl {
        total_voxels += t.total_voxels();
        limb_names.extend(t.limbs.iter().map(|l| l.name.clone()));
        normal_types.extend(t.limbs.iter().map(|l| l.normal_type));
    }
    if let Some(ref b) = barrel_vxl {
        total_voxels += b.total_voxels();
        limb_names.extend(b.limbs.iter().map(|l| l.name.clone()));
        normal_types.extend(b.limbs.iter().map(|l| l.normal_type));
    }

    let metadata = VoxelMetadata {
        vxl_name: vxl_name.to_string(),
        has_turret: turret_vxl.is_some(),
        has_barrel: barrel_vxl.is_some(),
        has_hva: hull_hva.is_some(),
        limb_count: limb_names.len(),
        total_voxels,
        hva_frames: hull_hva.as_ref().map(|h| h.num_frames).unwrap_or(0),
        normal_types,
        limb_names,
        width: cw,
        height: ch,
        body_facing: body_facing % 32,
        turret_facing: turret_facing % 32,
    };

    Ok(VoxelRenderOutput {
        width: cw,
        height: ch,
        rgba,
        metadata,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_synthetic_vxl_and_hva() -> (Vec<u8>, Vec<u8>) {
        // 2x2x2 voxel cube
        let sx = 2u8;
        let sy = 2u8;
        let sz = 2u8;
        let col_count = (sx as usize) * (sy as usize);
        let span_start_off = 0u32;
        let span_end_off = (col_count * 4) as u32;
        let span_data_off = (col_count * 8) as u32;

        let mut span_starts = Vec::new();
        let mut span_ends = Vec::new();
        let mut span_data = Vec::new();
        for _ in 0..col_count {
            let start = span_data.len() as i32;
            span_data.push(0); // skip 0
            span_data.push(2); // count 2
            span_data.push(18); // color in house remap band 16..=31
            span_data.push(1); // normal
            span_data.push(20); // color in house remap band 16..=31
            span_data.push(1); // normal
            span_data.push(2); // trailing count
            let end = (span_data.len() - 1) as i32;
            span_starts.push(start);
            span_ends.push(end);
        }

        let mut body = Vec::new();
        for s in span_starts {
            body.extend_from_slice(&s.to_le_bytes());
        }
        for e in span_ends {
            body.extend_from_slice(&e.to_le_bytes());
        }
        body.extend_from_slice(&span_data);

        let mut vxl = vec![0u8; VXL_HEADER_SIZE];
        vxl[..15].copy_from_slice(b"Voxel Animation");
        vxl[16..20].copy_from_slice(&1u32.to_le_bytes()); // palette_count
        vxl[20..24].copy_from_slice(&1u32.to_le_bytes()); // limb_count
        vxl[24..28].copy_from_slice(&1u32.to_le_bytes()); // tailer_count
        vxl[28..32].copy_from_slice(&(body.len() as u32).to_le_bytes());
        vxl[32] = 16;
        vxl[33] = 31;

        let mut lh = [0u8; VXL_LIMB_HEADER_SIZE];
        lh[..4].copy_from_slice(b"HULL");
        lh[16..20].copy_from_slice(&0u32.to_le_bytes());
        vxl.extend_from_slice(&lh);
        vxl.extend_from_slice(&body);

        let mut lt = [0u8; VXL_LIMB_TAILER_SIZE];
        lt[0..4].copy_from_slice(&span_start_off.to_le_bytes());
        lt[4..8].copy_from_slice(&span_end_off.to_le_bytes());
        lt[8..12].copy_from_slice(&span_data_off.to_le_bytes());
        lt[12..16].copy_from_slice(&1.0f32.to_le_bytes());
        // identity 3x4
        lt[16..20].copy_from_slice(&1.0f32.to_le_bytes());
        lt[36..40].copy_from_slice(&1.0f32.to_le_bytes());
        lt[56..60].copy_from_slice(&1.0f32.to_le_bytes());
        // min/max bounds
        lt[64..68].copy_from_slice(&(-1.0f32).to_le_bytes());
        lt[68..72].copy_from_slice(&(-1.0f32).to_le_bytes());
        lt[72..76].copy_from_slice(&(0.0f32).to_le_bytes());
        lt[76..80].copy_from_slice(&(1.0f32).to_le_bytes());
        lt[80..84].copy_from_slice(&(1.0f32).to_le_bytes());
        lt[84..88].copy_from_slice(&(2.0f32).to_le_bytes());
        lt[88] = sx;
        lt[89] = sy;
        lt[90] = sz;
        lt[91] = 4; // RA2 normal type
        vxl.extend_from_slice(&lt);

        let mut hva = vec![0u8; HVA_HEADER_SIZE];
        hva[..4].copy_from_slice(b"TEST");
        hva[16..20].copy_from_slice(&1u32.to_le_bytes());
        hva[20..24].copy_from_slice(&1u32.to_le_bytes());
        let mut sname = [0u8; 16];
        sname[..4].copy_from_slice(b"HULL");
        hva.extend_from_slice(&sname);
        let id_mat: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        for f in id_mat {
            hva.extend_from_slice(&f.to_le_bytes());
        }

        (vxl, hva)
    }

    #[test]
    fn test_vxl_hva_roundtrip_and_render() {
        let (vxl_bytes, hva_bytes) = build_synthetic_vxl_and_hva();
        let vxl = VxlFile::from_bytes(&vxl_bytes).expect("valid vxl");
        let hva = HvaFile::from_bytes(&hva_bytes).expect("valid hva");

        assert_eq!(vxl.limbs.len(), 1);
        assert_eq!(vxl.limbs[0].name, "HULL");
        assert_eq!(vxl.total_voxels(), 8);
        assert_eq!(vxl.limbs[0].normal_type, 4);
        assert_eq!(hva.num_frames, 1);
        assert_eq!(hva.section_names[0], "HULL");

        let pal = Palette::from_bytes(&vec![32u8; 768]).expect("valid pal");
        let rgba = render_voxel_buffers(&vxl, Some(&hva), None, None, None, None, &pal, 128, 128, 4, 8, "soviet", 1.0);
        let opaque_pixels = rgba.chunks_exact(4).filter(|p| p[3] == 255).count();
        assert!(opaque_pixels > 50, "Expected rendered voxel pixels, got {opaque_pixels}");
    }
}
