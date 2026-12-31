//! Clean-room Westwood WAV / Microsoft IMA ADPCM (`0x0011`) decoder.
//!
//! Reads audio entries read-only from:
//! - `theme.mix` (music tracks such as `hm2.wav`, `drok.wav`, `in_deep.wav`, ...)
//! - `language.mix -> audio.mix` (sound effects & EVA announcer clips)
//!
//! Converts compressed IMA ADPCM (mono or stereo, 4-byte interleaved blocks) into
//! canonical 16-bit signed little-endian PCM WAV bytes playable by Android
//! `AudioTrack` or `MediaPlayer` with zero external dependencies.

use crate::map_renderer::find_file_ci;
use crate::mix::MixArchive;
use serde::Serialize;
use std::path::Path;

const IMA_INDEX_TABLE: [i32; 16] = [
    -1, -1, -1, -1, 2, 4, 6, 8,
    -1, -1, -1, -1, 2, 4, 6, 8,
];

const IMA_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17,
    19, 21, 23, 25, 28, 31, 34, 37, 41, 45,
    50, 55, 60, 66, 73, 80, 88, 97, 107, 118,
    130, 143, 157, 173, 190, 209, 230, 253, 279, 307,
    337, 371, 408, 449, 494, 544, 598, 658, 724, 796,
    876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066,
    2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358,
    5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899,
    15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

#[derive(Debug, Clone, Serialize)]
pub struct AudioEntryInfo {
    /// "theme" or "audio"
    pub source: String,
    pub name: String,
    pub label: String,
    pub category: String,
    pub size_bytes: u32,
}

pub struct DecodedPcm {
    pub sample_rate: u32,
    pub channels: u16,
    pub pcm16: Vec<i16>,
}

fn read_u16_le(data: &[u8], off: usize) -> Option<u16> {
    let s = data.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_i16_le(data: &[u8], off: usize) -> Option<i16> {
    let s = data.get(off..off.checked_add(2)?)?;
    Some(i16::from_le_bytes([s[0], s[1]]))
}

fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
    let s = data.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn decode_ima_nibble(nibble: u8, predictor: &mut i32, step_index: &mut i32) -> i16 {
    let step = IMA_STEP_TABLE[(*step_index).clamp(0, 88) as usize];
    let mut diff = step >> 3;
    if (nibble & 1) != 0 {
        diff += step >> 2;
    }
    if (nibble & 2) != 0 {
        diff += step >> 1;
    }
    if (nibble & 4) != 0 {
        diff += step;
    }
    if (nibble & 8) != 0 {
        *predictor -= diff;
    } else {
        *predictor += diff;
    }
    *predictor = (*predictor).clamp(-32768, 32767);
    *step_index = (*step_index + IMA_INDEX_TABLE[(nibble & 0x0F) as usize]).clamp(0, 88);
    *predictor as i16
}

fn decode_ima_adpcm_blocks(
    raw_data: &[u8],
    channels: usize,
    block_align: usize,
) -> Result<Vec<i16>, String> {
    if channels != 1 && channels != 2 {
        return Err(format!("Unsupported IMA ADPCM channel count: {channels}"));
    }
    let header_bytes = channels * 4;
    if block_align < header_bytes {
        return Err(format!("Invalid IMA ADPCM block_align: {block_align}"));
    }

    let mut out = Vec::with_capacity(raw_data.len() * 2);
    let mut pos = 0usize;

    while pos + header_bytes <= raw_data.len() {
        let block_end = (pos + block_align).min(raw_data.len());
        let mut pred = [0i32; 2];
        let mut idx = [0i32; 2];

        for ch in 0..channels {
            let h_off = pos + ch * 4;
            pred[ch] = read_i16_le(raw_data, h_off).unwrap_or(0) as i32;
            idx[ch] = (raw_data[h_off + 2] as i32).clamp(0, 88);
        }
        // Emit initial header sample frame
        for ch in 0..channels {
            out.push(pred[ch] as i16);
        }

        let mut p = pos + header_bytes;
        if channels == 1 {
            while p < block_end {
                let b = raw_data[p];
                p += 1;
                out.push(decode_ima_nibble(b & 0x0F, &mut pred[0], &mut idx[0]));
                out.push(decode_ima_nibble((b >> 4) & 0x0F, &mut pred[0], &mut idx[0]));
            }
        } else {
            // Stereo Microsoft IMA ADPCM interleaves 4-byte words (8 samples) per channel
            while p + 8 <= block_end {
                let mut l_samples = [0i16; 8];
                let mut r_samples = [0i16; 8];
                for i in 0..4 {
                    let b = raw_data[p + i];
                    l_samples[i * 2] = decode_ima_nibble(b & 0x0F, &mut pred[0], &mut idx[0]);
                    l_samples[i * 2 + 1] = decode_ima_nibble((b >> 4) & 0x0F, &mut pred[0], &mut idx[0]);
                }
                for i in 0..4 {
                    let b = raw_data[p + 4 + i];
                    r_samples[i * 2] = decode_ima_nibble(b & 0x0F, &mut pred[1], &mut idx[1]);
                    r_samples[i * 2 + 1] = decode_ima_nibble((b >> 4) & 0x0F, &mut pred[1], &mut idx[1]);
                }
                for i in 0..8 {
                    out.push(l_samples[i]);
                    out.push(r_samples[i]);
                }
                p += 8;
            }
        }

        pos += block_align;
    }

    Ok(out)
}

/// Parses a RIFF/WAVE buffer (PCM 8/16-bit or IMA ADPCM 0x0011) into 16-bit PCM samples.
pub fn decode_wav_to_pcm16(wav_bytes: &[u8]) -> Result<DecodedPcm, String> {
    if wav_bytes.len() < 44 || &wav_bytes[0..4] != b"RIFF" || &wav_bytes[8..12] != b"WAVE" {
        return Err("Not a valid RIFF/WAVE file".to_string());
    }

    let mut audio_format: u16 = 0;
    let mut channels: u16 = 0;
    let mut sample_rate: u32 = 0;
    let mut block_align: u16 = 0;
    let mut bits_per_sample: u16 = 0;
    let mut data_slice: Option<&[u8]> = None;

    let mut off = 12usize;
    while off + 8 <= wav_bytes.len() {
        let id = &wav_bytes[off..off + 4];
        let chunk_size = read_u32_le(wav_bytes, off + 4).unwrap_or(0) as usize;
        let payload_start = off + 8;
        let payload_end = payload_start.saturating_add(chunk_size).min(wav_bytes.len());

        if id == b"fmt " && payload_end >= payload_start + 16 {
            audio_format = read_u16_le(wav_bytes, payload_start).unwrap_or(0);
            channels = read_u16_le(wav_bytes, payload_start + 2).unwrap_or(1);
            sample_rate = read_u32_le(wav_bytes, payload_start + 4).unwrap_or(22050);
            block_align = read_u16_le(wav_bytes, payload_start + 12).unwrap_or(0);
            bits_per_sample = read_u16_le(wav_bytes, payload_start + 14).unwrap_or(16);
        } else if id == b"data" {
            data_slice = Some(&wav_bytes[payload_start..payload_end]);
            break;
        }

        // RIFF chunks are word-aligned (padded to even size)
        let padded = chunk_size + (chunk_size & 1);
        off = payload_start.saturating_add(padded);
    }

    let data = data_slice.ok_or("WAVE file missing 'data' chunk")?;
    let ch = channels.clamp(1, 2);

    let pcm16 = match audio_format {
        0x0001 => {
            if bits_per_sample == 8 {
                data.iter().map(|&b| ((b as i16) - 128) * 256).collect()
            } else {
                data.chunks_exact(2)
                    .map(|c| i16::from_le_bytes([c[0], c[1]]))
                    .collect()
            }
        }
        0x0011 => decode_ima_adpcm_blocks(data, ch as usize, block_align as usize)?,
        other => return Err(format!("Unsupported WAV format tag: 0x{other:04X}")),
    };

    Ok(DecodedPcm {
        sample_rate: sample_rate.max(8000),
        channels: ch,
        pcm16,
    })
}

/// Encodes decoded 16-bit PCM samples into a canonical 44-byte header RIFF/WAVE file.
pub fn encode_pcm16_wav(pcm: &DecodedPcm) -> Vec<u8> {
    let data_bytes = (pcm.pcm16.len() * 2) as u32;
    let byte_rate = pcm.sample_rate * pcm.channels as u32 * 2;
    let block_align = pcm.channels * 2;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);

    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // WAVE_FORMAT_PCM
    out.extend_from_slice(&pcm.channels.to_le_bytes());
    out.extend_from_slice(&pcm.sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for s in &pcm.pcm16 {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

const KNOWN_THEMES: &[(&str, &str)] = &[
    ("hm2.wav", "Hell March 2"),
    ("power.wav", "Power"),
    ("fortifik.wav", "Fortification"),
    ("tension.wav", "Tension"),
    ("drok.wav", "Drok"),
    ("indark.wav", "In Deep"),
    ("c_force.wav", "Crush"),
    ("grinder.wav", "Grinder"),
    ("blowitup.wav", "Blow It Up"),
    ("jank.wav", "Jank"),
    ("burn.wav", "Burn"),
    ("tense.wav", "Tense"),
    ("200meter.wav", "200 Meters"),
    ("duskhour.wav", "Dusk Hour"),
    ("ready.wav", "Ready The Army"),
    ("ra2intro.wav", "RA2 Intro Theme"),
];

const KNOWN_SFX: &[(&str, &str, &str)] = &[
    ("uclick.wav", "UI Click", "UI"),
    ("uplace.wav", "Build Place", "UI"),
    ("usell.wav", "Sell Structure", "UI"),
    ("vtanataa.wav", "Grizzly Attack", "SFX"),
    ("igiseaa.wav", "GI Select", "Unit"),
    ("igimova.wav", "GI Move", "Unit"),
    ("igiataa.wav", "GI Attack", "Unit"),
    ("vtana1a.wav", "Tank Select", "Unit"),
    ("vtanmoa.wav", "Tank Move", "Unit"),
    ("gtnkfir1.wav", "105mm Cannon", "SFX"),
    ("bexp1a.wav", "Explosion A", "SFX"),
    ("bexp2a.wav", "Explosion B", "SFX"),
    ("csf_001.wav", "EVA Ready", "EVA"),
    ("ceva001.wav", "Construction Complete", "EVA"),
    ("ceva002.wav", "Unit Ready", "EVA"),
    ("ceva003.wav", "Building", "EVA"),
    ("ceva004.wav", "Low Power", "EVA"),
    ("ceva005.wav", "Insufficient Funds", "EVA"),
];

/// Discovers real playable audio tracks from `theme.mix` and `language.mix -> audio.mix`.
pub fn list_available_audio(asset_dir: &str) -> Vec<AudioEntryInfo> {
    let root = Path::new(asset_dir);
    let mut out = Vec::new();

    if let Some(theme_path) = find_file_ci(root, "theme.mix") {
        if let Ok((_, theme_mix)) = MixArchive::open_file(&theme_path) {
            for &(name, label) in KNOWN_THEMES {
                if let Some(e) = theme_mix.find_by_name(name) {
                    out.push(AudioEntryInfo {
                        source: "theme".to_string(),
                        name: name.to_string(),
                        label: label.to_string(),
                        category: "Music".to_string(),
                        size_bytes: e.size as u32,
                    });
                }
            }
        }
    }

    if let Some(lang_path) = find_file_ci(root, "language.mix") {
        if let Ok((mut lang_file, lang_mix)) = MixArchive::open_file(&lang_path) {
            if let Some(audio_entry) = lang_mix.find_by_name("audio.mix") {
                let base = lang_mix.body_offset + audio_entry.offset;
                if let Ok(audio_mix) = MixArchive::parse_from_reader(&mut lang_file, base, audio_entry.size) {
                    for &(name, label, cat) in KNOWN_SFX {
                        if let Some(e) = audio_mix.find_by_name(name) {
                            out.push(AudioEntryInfo {
                                source: "audio".to_string(),
                                name: name.to_string(),
                                label: label.to_string(),
                                category: cat.to_string(),
                                size_bytes: e.size as u32,
                            });
                        }
                    }
                }
            }
        }
    }

    out
}

/// Decodes an entry from `theme.mix` or `language.mix -> audio.mix` to canonical PCM16 WAV bytes.
pub fn decode_audio_entry_to_wav(
    asset_dir: &str,
    source: &str,
    entry_name: &str,
) -> Result<Vec<u8>, String> {
    let root = Path::new(asset_dir);
    let raw = match source.to_ascii_lowercase().as_str() {
        "theme" => {
            let p = find_file_ci(root, "theme.mix").ok_or("theme.mix not found")?;
            let (mut f, mix) = MixArchive::open_file(&p)?;
            let e = mix
                .find_by_name(entry_name)
                .ok_or_else(|| format!("Track '{entry_name}' not found in theme.mix"))?;
            mix.read_entry_bytes(&mut f, 0, e)?
        }
        "audio" => {
            let p = find_file_ci(root, "language.mix").ok_or("language.mix not found")?;
            let (mut f, lang_mix) = MixArchive::open_file(&p)?;
            let ae = lang_mix
                .find_by_name("audio.mix")
                .ok_or("audio.mix not found inside language.mix")?;
            let abase = lang_mix.body_offset + ae.offset;
            let audio_mix = MixArchive::parse_from_reader(&mut f, abase, ae.size)?;
            let e = audio_mix
                .find_by_name(entry_name)
                .ok_or_else(|| format!("SFX '{entry_name}' not found in audio.mix"))?;
            audio_mix.read_entry_bytes(&mut f, abase, e)?
        }
        other => return Err(format!("Unknown audio source: {other}")),
    };

    let pcm = decode_wav_to_pcm16(&raw)?;
    Ok(encode_pcm16_wav(&pcm))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ima_adpcm_mono_decode_and_wav_header() {
        // Construct a minimal valid mono IMA ADPCM WAV (1 block of 8 bytes = 1 header sample + 8 nibble samples)
        let mut block = Vec::new();
        block.extend_from_slice(&0i16.to_le_bytes()); // predictor = 0
        block.push(20); // step_index = 20
        block.push(0); // reserved
        block.extend_from_slice(&[0x31, 0x52, 0x94, 0xA3]);

        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36u32 + block.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&0x0011u16.to_le_bytes()); // IMA ADPCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&22050u32.to_le_bytes());
        wav.extend_from_slice(&11025u32.to_le_bytes());
        wav.extend_from_slice(&(block.len() as u16).to_le_bytes());
        wav.extend_from_slice(&4u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(block.len() as u32).to_le_bytes());
        wav.extend_from_slice(&block);

        let pcm = decode_wav_to_pcm16(&wav).expect("valid IMA ADPCM");
        assert_eq!(pcm.sample_rate, 22050);
        assert_eq!(pcm.channels, 1);
        assert_eq!(pcm.pcm16.len(), 9); // 1 header + 8 decoded nibbles
        assert!(pcm.pcm16.iter().any(|&s| s != 0));

        let out_wav = encode_pcm16_wav(&pcm);
        assert_eq!(&out_wav[0..4], b"RIFF");
        assert_eq!(&out_wav[8..12], b"WAVE");
        assert_eq!(u16::from_le_bytes([out_wav[20], out_wav[21]]), 1); // PCM
        assert_eq!(out_wav.len(), 44 + pcm.pcm16.len() * 2);
    }
}
