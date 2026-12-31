use crate::csf::{parse_csf_header, CsfSummary};
use crate::ini::{summarize_art, summarize_rules, ArtSummary, RulesSummary};
use crate::mix::{parse_lmd, westwood_id, MixArchive};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct MixStatus {
    pub filename: String,
    pub status: String, // "ok" | "empty" | "missing" | "error"
    pub size_bytes: u64,
    pub encrypted: bool,
    pub has_checksum: bool,
    pub entry_count: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NestedMixStatus {
    pub parent: String,
    pub name: String,
    pub size_bytes: u64,
    pub encrypted: Option<bool>,
    pub entry_count: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InspectionReport {
    pub root_dir: String,
    pub skirmish_ready: bool,
    pub campaign_ready: bool,
    pub mix_files: Vec<MixStatus>,
    pub nested_archives: Vec<NestedMixStatus>,
    pub rules: Option<RulesSummary>,
    pub art: Option<ArtSummary>,
    pub csf: Option<CsfSummary>,
    pub map_names: Vec<String>,
    pub theme_tracks: Vec<String>,
    pub taunt_count: usize,
    pub warnings: Vec<String>,
}

const KNOWN_THEMES: &[&str] = &[
    "grinder.wav",
    "200meter.wav",
    "power.wav",
    "fortific.wav",
    "tension.wav",
    "blowitup.wav",
    "destroy.wav",
    "burn.wav",
    "jank.wav",
    "motorize.wav",
    "hm2.wav",
    "indepth.wav",
    "killsite.wav",
    "ready.wav",
    "generato.wav",
    "probing.wav",
    "score.wav",
];

fn find_file_case_insensitive(dir: &Path, target: &str) -> Option<PathBuf> {
    let target_lower = target.to_ascii_lowercase();
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().to_ascii_lowercase() == target_lower {
            let path = entry.path();
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

fn find_dir_case_insensitive(dir: &Path, target: &str) -> Option<PathBuf> {
    let target_lower = target.to_ascii_lowercase();
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().to_ascii_lowercase() == target_lower {
            let path = entry.path();
            if path.is_dir() {
                return Some(path);
            }
        }
    }
    None
}

fn inspect_top_mix(dir: &Path, filename: &str) -> (MixStatus, Option<(PathBuf, MixArchive)>) {
    let Some(path) = find_file_case_insensitive(dir, filename) else {
        return (
            MixStatus {
                filename: filename.to_string(),
                status: "missing".to_string(),
                size_bytes: 0,
                encrypted: false,
                has_checksum: false,
                entry_count: 0,
                error: None,
            },
            None,
        );
    };

    let size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if size_bytes == 0 {
        return (
            MixStatus {
                filename: filename.to_string(),
                status: "empty".to_string(),
                size_bytes: 0,
                encrypted: false,
                has_checksum: false,
                entry_count: 0,
                error: Some("Zero-byte placeholder file".to_string()),
            },
            None,
        );
    }

    match MixArchive::open_file(&path) {
        Ok((_file, archive)) => (
            MixStatus {
                filename: filename.to_string(),
                status: "ok".to_string(),
                size_bytes,
                encrypted: archive.encrypted,
                has_checksum: archive.has_checksum,
                entry_count: archive.file_count,
                error: None,
            },
            Some((path, archive)),
        ),
        Err(err) => (
            MixStatus {
                filename: filename.to_string(),
                status: "error".to_string(),
                size_bytes,
                encrypted: false,
                has_checksum: false,
                entry_count: 0,
                error: Some(err),
            },
            None,
        ),
    }
}

pub fn inspect_directory(root_dir: &str) -> InspectionReport {
    let root = Path::new(root_dir);
    let mut warnings = Vec::new();
    let mut nested_archives = Vec::new();
    let mut rules_summary = None;
    let mut art_summary = None;
    let mut csf_summary = None;
    let mut map_names = Vec::new();
    let mut theme_tracks = Vec::new();

    let (ra2_status, ra2_open) = inspect_top_mix(root, "ra2.mix");
    let (lang_status, lang_open) = inspect_top_mix(root, "language.mix");
    let (multi_status, multi_open) = inspect_top_mix(root, "multi.mix");
    let (theme_status, theme_open) = inspect_top_mix(root, "theme.mix");
    let (maps01_status, _) = inspect_top_mix(root, "maps01.mix");
    let (maps02_status, _) = inspect_top_mix(root, "maps02.mix");
    let (movies01_status, _) = inspect_top_mix(root, "movies01.mix");
    let (movies02_status, _) = inspect_top_mix(root, "movies02.mix");

    // Inspect ra2.mix nested archives, rules.ini, and art.ini
    if let Some((path, ra2_mix)) = ra2_open {
        if let Ok(mut file) = fs::File::open(&path) {
            // Read embedded LMD to show real nested filenames
            let mut lmd_names = Vec::new();
            if let Some(lmd_entry) = ra2_mix.find_by_name("local mix database.dat") {
                if let Ok(bytes) = ra2_mix.read_entry_bytes(&mut file, 0, lmd_entry) {
                    lmd_names = parse_lmd(&bytes);
                }
            }
            let lmd_map: HashMap<u32, String> = lmd_names
                .into_iter()
                .map(|n| (westwood_id(&n), n))
                .collect();

            for entry in &ra2_mix.entries {
                if let Some(name) = lmd_map.get(&entry.id) {
                    if name.to_ascii_lowercase().ends_with(".mix") {
                        let abs_off = ra2_mix.body_offset + entry.offset;
                        let sub = MixArchive::parse_from_reader(&mut file, abs_off, entry.size).ok();
                        nested_archives.push(NestedMixStatus {
                            parent: "ra2.mix".to_string(),
                            name: name.clone(),
                            size_bytes: entry.size,
                            encrypted: sub.as_ref().map(|s| s.encrypted),
                            entry_count: sub.as_ref().map(|s| s.file_count),
                        });
                    }
                }
            }
            nested_archives.sort_by(|a, b| a.name.cmp(&b.name));

            if let Some(local_entry) = ra2_mix.find_by_name("local.mix") {
                let local_base = ra2_mix.body_offset + local_entry.offset;
                match MixArchive::parse_from_reader(&mut file, local_base, local_entry.size) {
                    Ok(local_mix) => {
                        if let Some(r_entry) = local_mix.find_by_name("rules.ini") {
                            if let Ok(raw) = local_mix.read_entry_bytes(&mut file, local_base, r_entry) {
                                rules_summary = Some(summarize_rules(&raw));
                            }
                        } else {
                            warnings.push("rules.ini not found inside local.mix".to_string());
                        }
                        if let Some(a_entry) = local_mix.find_by_name("art.ini") {
                            if let Ok(raw) = local_mix.read_entry_bytes(&mut file, local_base, a_entry) {
                                art_summary = Some(summarize_art(&raw));
                            }
                        }
                    }
                    Err(e) => warnings.push(format!("Failed to parse nested local.mix: {e}")),
                }
            } else {
                warnings.push("local.mix not found inside ra2.mix".to_string());
            }
        }
    }

    // Inspect language.mix -> ra2.csf, audio.mix, cameo.mix
    if let Some((path, lang_mix)) = lang_open {
        if let Ok(mut file) = fs::File::open(&path) {
            for name in ["audio.mix", "cameo.mix"] {
                if let Some(entry) = lang_mix.find_by_name(name) {
                    let sub_base = lang_mix.body_offset + entry.offset;
                    let sub = MixArchive::parse_from_reader(&mut file, sub_base, entry.size).ok();
                    nested_archives.push(NestedMixStatus {
                        parent: "language.mix".to_string(),
                        name: name.to_string(),
                        size_bytes: entry.size,
                        encrypted: sub.as_ref().map(|s| s.encrypted),
                        entry_count: sub.as_ref().map(|s| s.file_count),
                    });
                }
            }
            if let Some(csf_entry) = lang_mix.find_by_name("ra2.csf") {
                if let Ok(raw) = lang_mix.read_entry_bytes(&mut file, 0, csf_entry) {
                    match parse_csf_header(&raw) {
                        Ok(summary) => csf_summary = Some(summary),
                        Err(e) => warnings.push(format!("Invalid ra2.csf: {e}")),
                    }
                }
            } else {
                warnings.push("ra2.csf not found inside language.mix".to_string());
            }
        }
    }

    // Inspect multi.mix -> embedded map list via LMD
    if let Some((path, multi_mix)) = multi_open {
        if let Ok(mut file) = fs::File::open(&path) {
            if let Some(lmd_entry) = multi_mix.find_by_name("local mix database.dat") {
                if let Ok(raw) = multi_mix.read_entry_bytes(&mut file, 0, lmd_entry) {
                    let mut names: Vec<String> = parse_lmd(&raw)
                        .into_iter()
                        .filter(|n| n.to_ascii_lowercase().ends_with(".map"))
                        .collect();
                    names.sort();
                    map_names = names;
                }
            }
            if map_names.is_empty() {
                map_names = multi_mix
                    .entries
                    .iter()
                    .map(|e| format!("0x{:08X} ({} B)", e.id, e.size))
                    .collect();
            }
        }
    }

    // Inspect theme.mix track IDs
    if let Some((_path, theme_mix)) = theme_open {
        let lookup: HashMap<u32, &str> = KNOWN_THEMES
            .iter()
            .map(|&name| (westwood_id(name), name))
            .collect();
        for entry in &theme_mix.entries {
            if let Some(&name) = lookup.get(&entry.id) {
                theme_tracks.push(format!("{name} ({:.2} MB)", entry.size as f64 / 1_048_576.0));
            } else {
                theme_tracks.push(format!(
                    "0x{:08X} ({:.2} MB)",
                    entry.id,
                    entry.size as f64 / 1_048_576.0
                ));
            }
        }
        theme_tracks.sort();
    }

    // Count Taunts/*.wav
    let taunt_count = find_dir_case_insensitive(root, "Taunts")
        .and_then(|dir| fs::read_dir(dir).ok())
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .ends_with(".wav")
                })
                .count()
        })
        .unwrap_or(0);

    let skirmish_ready = ra2_status.status == "ok"
        && lang_status.status == "ok"
        && multi_status.status == "ok"
        && rules_summary.is_some();

    let campaign_ready = maps01_status.status == "ok"
        && maps02_status.status == "ok"
        && movies01_status.status == "ok"
        && movies02_status.status == "ok";

    if !campaign_ready {
        warnings.push(
            "Campaign files missing or zero-byte (maps01/02.mix, movies01/02.mix). Skirmish/MP assets only."
                .to_string(),
        );
    }

    InspectionReport {
        root_dir: root_dir.to_string(),
        skirmish_ready,
        campaign_ready,
        mix_files: vec![
            ra2_status,
            lang_status,
            multi_status,
            theme_status,
            maps01_status,
            maps02_status,
            movies01_status,
            movies02_status,
        ],
        nested_archives,
        rules: rules_summary,
        art: art_summary,
        csf: csf_summary,
        map_names,
        theme_tracks,
        taunt_count,
        warnings,
    }
}
