use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
pub struct RulesSummary {
    pub size_bytes: usize,
    pub total_sections: usize,
    pub rules_name: Option<String>,
    pub countries: Vec<String>,
    pub sides: Vec<String>,
    pub infantry_count: usize,
    pub vehicle_count: usize,
    pub aircraft_count: usize,
    pub building_count: usize,
    pub superweapon_count: usize,
    pub warhead_count: usize,
    pub animation_count: usize,
    pub overlay_count: usize,
    pub voxel_anim_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArtSummary {
    pub size_bytes: usize,
    pub total_sections: usize,
}

/// Parses INI sections ignoring Westwood `;` comments (read-only).
pub fn parse_ini_sections(raw: &[u8]) -> HashMap<String, Vec<String>> {
    let text = String::from_utf8_lossy(raw);
    let mut sections: HashMap<String, Vec<String>> = HashMap::new();
    let mut current: Option<String> = None;

    for raw_line in text.lines() {
        let stripped = raw_line.split(';').next().unwrap_or("").trim();
        if stripped.is_empty() {
            continue;
        }
        if stripped.starts_with('[') && stripped.ends_with(']') && stripped.len() > 2 {
            let name = stripped[1..stripped.len() - 1].trim().to_string();
            sections.entry(name.clone()).or_default();
            current = Some(name);
        } else if let Some(ref sec) = current {
            sections.entry(sec.clone()).or_default().push(stripped.to_string());
        }
    }
    sections
}

fn list_values(sections: &HashMap<String, Vec<String>>, key: &str) -> Vec<String> {
    sections
        .get(key)
        .map(|lines| {
            lines
                .iter()
                .filter_map(|line| line.split_once('=').map(|(_, v)| v.trim().to_string()))
                .filter(|v| !v.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn count_section(sections: &HashMap<String, Vec<String>>, key: &str) -> usize {
    sections.get(key).map(|v| v.len()).unwrap_or(0)
}

pub fn summarize_rules(raw: &[u8]) -> RulesSummary {
    let sections = parse_ini_sections(raw);
    let rules_name = sections.get("General").and_then(|lines| {
        lines.iter().find_map(|line| {
            line.strip_prefix("Name=")
                .map(|v| v.trim().to_string())
        })
    });

    RulesSummary {
        size_bytes: raw.len(),
        total_sections: sections.len(),
        rules_name,
        countries: list_values(&sections, "Countries"),
        sides: list_values(&sections, "Sides"),
        infantry_count: count_section(&sections, "InfantryTypes"),
        vehicle_count: count_section(&sections, "VehicleTypes"),
        aircraft_count: count_section(&sections, "AircraftTypes"),
        building_count: count_section(&sections, "BuildingTypes"),
        superweapon_count: count_section(&sections, "SuperWeaponTypes"),
        warhead_count: count_section(&sections, "Warheads"),
        animation_count: count_section(&sections, "Animations"),
        overlay_count: count_section(&sections, "OverlayTypes"),
        voxel_anim_count: count_section(&sections, "VoxelAnims"),
    }
}

pub fn summarize_art(raw: &[u8]) -> ArtSummary {
    let sections = parse_ini_sections(raw);
    ArtSummary {
        size_bytes: raw.len(),
        total_sections: sections.len(),
    }
}
