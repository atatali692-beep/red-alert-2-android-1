use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct CsfSummary {
    pub size_bytes: usize,
    pub version: u32,
    pub label_count: u32,
    pub string_count: u32,
    pub language_id: u32,
    pub language_name: String,
}

fn read_u32_le(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn language_label(lang_id: u32) -> &'static str {
    match lang_id {
        0 => "English (US)",
        1 => "English (UK)",
        2 => "German",
        3 => "French",
        4 => "Spanish",
        5 => "Italian",
        6 => "Japanese",
        7 => "Jabberwockie",
        8 => "Korean",
        9 => "Chinese",
        _ => "Unknown",
    }
}

/// Parses a Westwood CSF string table header (magic: " FSC").
pub fn parse_csf_header(raw: &[u8]) -> Result<CsfSummary, String> {
    if raw.len() < 24 {
        return Err("CSF file too short".to_string());
    }
    if &raw[0..4] != b" FSC" {
        return Err("Invalid CSF magic header".to_string());
    }
    let version = read_u32_le(raw, 4);
    let label_count = read_u32_le(raw, 8);
    let string_count = read_u32_le(raw, 12);
    let language_id = read_u32_le(raw, 20);

    Ok(CsfSummary {
        size_bytes: raw.len(),
        version,
        label_count,
        string_count,
        language_id,
        language_name: language_label(language_id).to_string(),
    })
}
