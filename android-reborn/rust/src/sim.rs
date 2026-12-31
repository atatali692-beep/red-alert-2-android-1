//! Clean-room deterministic fixed-point RTS simulation core for Red Alert Reborn (Phase 3).
//!
//! Engineering principles:
//! - Strictly integer math inside the simulation loop (256 leptons = 1 cell, zero float drift).
//! - Deterministic SplitMix64 PRNG and FNV-1a 64-bit state hash (ready for Lockstep MP).
//! - Real stats loaded read-only from `rules.ini` inside `ra2.mix -> local.mix` (BYOF),
//!   including `[Unit]/[Building]` Cost/Strength/Speed/Power/Sight/Armor/Primary,
//!   `[Weapon]` Damage/ROF/Range, and `[Warhead] Verses` 11-armor percentage matrix.
//! - Built-in integer octile A* pathfinder, 32-facing hull/turret tracking,
//!   harvester economy, power-efficiency production, Skirmish AI, and RGBA8888 tactical renderer.

use crate::ini::parse_ini_sections;
use crate::lzo::decompress_format5_chunks;
use crate::map_renderer::find_file_ci;
use crate::mix::MixArchive;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::path::Path;
use std::sync::Mutex;

pub const LEPTONS_PER_CELL: i64 = 256;
pub const TICKS_PER_SECOND: u32 = 15; // Classic RA2 normal speed (~15 FPS sim ticks)

const MAX_ASTAR_EXPANSIONS: usize = 512;

/// Global thread-safe simulation instance managed across JNI calls.
static GLOBAL_SIM: Mutex<Option<Simulation>> = Mutex::new(None);

// ---------------------------------------------------------------------------
// Deterministic integer math helpers (zero floating point)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn range_usize(&mut self, max: usize) -> usize {
        if max == 0 {
            0
        } else {
            (self.next_u64() as usize) % max
        }
    }
}

#[derive(Clone, Copy)]
struct Fnv1a(u64);

impl Fnv1a {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    #[inline]
    fn feed_u64(&mut self, v: u64) {
        for b in v.to_le_bytes() {
            self.0 ^= b as u64;
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
    #[inline]
    fn feed_i64(&mut self, v: i64) {
        self.feed_u64(v as u64);
    }
    #[inline]
    fn feed_i32(&mut self, v: i32) {
        self.feed_u64(v as u64);
    }
    #[inline]
    fn feed_u32(&mut self, v: u32) {
        self.feed_u64(v as u64);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// Exact integer square root for non-negative i64 values.
pub fn isqrt64(n: i64) -> i64 {
    if n <= 0 {
        return 0;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

/// Maps a 2D delta vector `(dx, dy)` to one of 32 discrete RA2 facings (`0 = North/Up`, clockwise).
/// Pure integer math (zero trig).
fn vector_to_dir32(dx: i64, dy: i64) -> i32 {
    if dx == 0 && dy == 0 {
        return 0;
    }
    let ax = dx.abs();
    let ay = dy.abs();
    // Compute angle within octant using ratio scaled by 1000: tan(11.25°)=199, tan(22.5°)=414, tan(33.75°)=668, tan(45°)=1000
    let (major, minor) = if ax >= ay { (ax, ay) } else { (ay, ax) };
    let ratio = (minor * 1000) / major.max(1);
    let step_in_octant = if ratio < 100 {
        0
    } else if ratio < 303 {
        1
    } else if ratio < 534 {
        2
    } else if ratio < 821 {
        3
    } else {
        4
    };

    // Map into 0..31 clockwise starting from North (0, -1)
    let raw = match (dx >= 0, dy >= 0, ax >= ay) {
        (true, false, false) => step_in_octant,         // N -> NE
        (true, false, true) => 8 - step_in_octant,      // E -> NE
        (true, true, true) => 8 + step_in_octant,       // E -> SE
        (true, true, false) => 16 - step_in_octant,     // S -> SE
        (false, true, false) => 16 + step_in_octant,    // S -> SW
        (false, true, true) => 24 - step_in_octant,     // W -> SW
        (false, false, true) => 24 + step_in_octant,    // W -> NW
        (false, false, false) => 32 - step_in_octant,   // N -> NW
    };
    raw & 31
}

/// 32-direction unit vector lookup scaled by 100 (`(vx, vy)`).
const DIR32_VEC: [(i64, i64); 32] = [
    (0, -100), (20, -98), (38, -92), (56, -83),
    (71, -71), (83, -56), (92, -38), (98, -20),
    (100, 0), (98, 20), (92, 38), (83, 56),
    (71, 71), (56, 83), (38, 92), (20, 98),
    (0, 100), (-20, 98), (-38, 92), (-56, 83),
    (-71, 71), (-83, 56), (-92, 38), (-98, 20),
    (-100, 0), (-98, -20), (-92, -38), (-83, -56),
    (-71, -71), (-56, -83), (-38, -92), (-20, -98),
];

fn step_facing(current: i32, target: i32, max_turn: i32) -> i32 {
    let diff = ((target - current + 48) & 31) - 16;
    if diff.abs() <= max_turn {
        target & 31
    } else if diff > 0 {
        (current + max_turn) & 31
    } else {
        (current - max_turn + 32) & 31
    }
}

// ---------------------------------------------------------------------------
// Real rules.ini Database (Read-only subset for simulation balance)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ArmorType {
    None = 0,
    Flak = 1,
    Plate = 2,
    Light = 3,
    Medium = 4,
    Heavy = 5,
    Wood = 6,
    Steel = 7,
    Concrete = 8,
    Special1 = 9,
    Special2 = 10,
}

impl ArmorType {
    fn from_ini(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" => Self::None,
            "flak" => Self::Flak,
            "plate" => Self::Plate,
            "light" => Self::Light,
            "medium" => Self::Medium,
            "heavy" => Self::Heavy,
            "wood" => Self::Wood,
            "steel" => Self::Steel,
            "concrete" => Self::Concrete,
            "special_1" => Self::Special1,
            "special_2" => Self::Special2,
            _ => Self::Light,
        }
    }
}

#[derive(Debug, Clone)]
pub struct WarheadDef {
    /// Percentage multipliers for each of the 11 armor classes (100 = 1.0x).
    pub verses_pct: [i32; 11],
}

impl Default for WarheadDef {
    fn default() -> Self {
        Self {
            verses_pct: [100; 11],
        }
    }
}

#[derive(Debug, Clone)]
pub struct WeaponDef {
    pub name: String,
    pub damage: i32,
    pub rof_ticks: u32,
    pub range_leptons: i64,
    pub warhead: String,
}

#[derive(Debug, Clone)]
pub struct UnitDef {
    pub code: String,
    pub label: String,
    pub cost: i32,
    pub max_hp: i32,
    /// Speed in leptons per tick.
    pub speed_leptons: i64,
    pub sight_cells: i32,
    pub armor: ArmorType,
    pub primary_weapon: Option<String>,
    pub has_turret: bool,
    pub is_harvester: bool,
    pub is_infantry: bool,
    pub build_ticks: u32,
}

#[derive(Debug, Clone)]
pub struct BuildingDef {
    pub code: String,
    pub label: String,
    pub cost: i32,
    pub max_hp: i32,
    /// Positive = generates power, negative = consumes power.
    pub power: i32,
    pub armor: ArmorType,
    pub primary_weapon: Option<String>,
    pub is_conyard: bool,
    pub is_refinery: bool,
    pub is_barracks: bool,
    pub is_factory: bool,
    pub size_cells: i32,
}

#[derive(Debug, Clone)]
pub struct RulesDb {
    pub loaded_from_ini: bool,
    pub units: HashMap<String, UnitDef>,
    pub buildings: HashMap<String, BuildingDef>,
    pub weapons: HashMap<String, WeaponDef>,
    pub warheads: HashMap<String, WarheadDef>,
}

fn ini_lookup<'a>(sections: &'a HashMap<String, Vec<String>>, sec: &str, key: &str) -> Option<&'a str> {
    let lines = sections.get(sec)?;
    for line in lines {
        if let Some((k, v)) = line.split_once('=') {
            if k.trim().eq_ignore_ascii_case(key) {
                return Some(v.trim());
            }
        }
    }
    None
}

fn parse_ini_int(sections: &HashMap<String, Vec<String>>, sec: &str, key: &str, default: i32) -> i32 {
    ini_lookup(sections, sec, key)
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(default)
}

fn parse_ini_range_leptons(
    sections: &HashMap<String, Vec<String>>,
    sec: &str,
    key: &str,
    default_cells_tenths: i64,
) -> i64 {
    if let Some(raw) = ini_lookup(sections, sec, key) {
        // Parse integer and optional fractional digit deterministically without float.
        let mut parts = raw.split('.');
        let whole = parts.next().and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
        let frac = parts
            .next()
            .and_then(|s| {
                let d = s.chars().next()?.to_digit(10)? as i64;
                Some(d)
            })
            .unwrap_or(0);
        let tenths = whole * 10 + frac;
        if tenths > 0 {
            return (tenths * LEPTONS_PER_CELL) / 10;
        }
    }
    (default_cells_tenths * LEPTONS_PER_CELL) / 10
}

fn parse_verses(raw: &str) -> [i32; 11] {
    let mut out = [100i32; 11];
    for (i, token) in raw.split(',').take(11).enumerate() {
        let cleaned = token.trim().trim_end_matches('%');
        if let Ok(v) = cleaned.parse::<i32>() {
            out[i] = v.clamp(0, 400);
        }
    }
    out
}

impl RulesDb {
    /// Clean baseline defaults mirroring RA2 v1.006 balance, overridden by real `rules.ini` when present.
    pub fn defaults() -> Self {
        let mut warheads = HashMap::new();
        warheads.insert(
            "SA".into(),
            WarheadDef {
                verses_pct: [100, 100, 100, 50, 25, 25, 50, 25, 25, 100, 100],
            },
        );
        warheads.insert(
            "AP".into(),
            WarheadDef {
                verses_pct: [30, 30, 30, 75, 100, 100, 60, 75, 50, 100, 100],
            },
        );
        warheads.insert(
            "SSA".into(),
            WarheadDef {
                verses_pct: [100, 100, 100, 60, 40, 25, 50, 40, 25, 100, 100],
            },
        );

        let mut weapons = HashMap::new();
        weapons.insert(
            "M60".into(),
            WeaponDef {
                name: "M60".into(),
                damage: 15,
                rof_ticks: 16,
                range_leptons: 4 * LEPTONS_PER_CELL,
                warhead: "SA".into(),
            },
        );
        weapons.insert(
            "105mm".into(),
            WeaponDef {
                name: "105mm".into(),
                damage: 65,
                rof_ticks: 48,
                range_leptons: (55 * LEPTONS_PER_CELL) / 10,
                warhead: "AP".into(),
            },
        );
        weapons.insert(
            "120mm".into(),
            WeaponDef {
                name: "120mm".into(),
                damage: 90,
                rof_ticks: 58,
                range_leptons: (58 * LEPTONS_PER_CELL) / 10,
                warhead: "AP".into(),
            },
        );
        weapons.insert(
            "20mm".into(),
            WeaponDef {
                name: "20mm".into(),
                damage: 28,
                rof_ticks: 22,
                range_leptons: (48 * LEPTONS_PER_CELL) / 10,
                warhead: "SA".into(),
            },
        );
        weapons.insert(
            "Vulcan2".into(),
            WeaponDef {
                name: "Vulcan2".into(),
                damage: 32,
                rof_ticks: 18,
                range_leptons: 5 * LEPTONS_PER_CELL,
                warhead: "SA".into(),
            },
        );

        let mut units = HashMap::new();
        units.insert(
            "E1".into(),
            UnitDef {
                code: "E1".into(),
                label: "GI".into(),
                cost: 200,
                max_hp: 125,
                speed_leptons: 18,
                sight_cells: 5,
                armor: ArmorType::None,
                primary_weapon: Some("M60".into()),
                has_turret: false,
                is_harvester: false,
                is_infantry: true,
                build_ticks: 35,
            },
        );
        units.insert(
            "E2".into(),
            UnitDef {
                code: "E2".into(),
                label: "Conscript".into(),
                cost: 100,
                max_hp: 125,
                speed_leptons: 18,
                sight_cells: 5,
                armor: ArmorType::None,
                primary_weapon: Some("M60".into()),
                has_turret: false,
                is_harvester: false,
                is_infantry: true,
                build_ticks: 25,
            },
        );
        units.insert(
            "MTNK".into(),
            UnitDef {
                code: "MTNK".into(),
                label: "Grizzly Tank".into(),
                cost: 700,
                max_hp: 300,
                speed_leptons: 28,
                sight_cells: 6,
                armor: ArmorType::Heavy,
                primary_weapon: Some("105mm".into()),
                has_turret: true,
                is_harvester: false,
                is_infantry: false,
                build_ticks: 70,
            },
        );
        units.insert(
            "HTNK".into(),
            UnitDef {
                code: "HTNK".into(),
                label: "Rhino Tank".into(),
                cost: 900,
                max_hp: 400,
                speed_leptons: 24,
                sight_cells: 6,
                armor: ArmorType::Heavy,
                primary_weapon: Some("120mm".into()),
                has_turret: true,
                is_harvester: false,
                is_infantry: false,
                build_ticks: 85,
            },
        );
        units.insert(
            "CMIN".into(),
            UnitDef {
                code: "CMIN".into(),
                label: "Harvester".into(),
                cost: 1400,
                max_hp: 1000,
                speed_leptons: 18,
                sight_cells: 5,
                armor: ArmorType::Medium,
                primary_weapon: None,
                has_turret: false,
                is_harvester: true,
                is_infantry: false,
                build_ticks: 95,
            },
        );
        units.insert(
            "HARV".into(),
            UnitDef {
                code: "HARV".into(),
                label: "War Miner".into(),
                cost: 1400,
                max_hp: 1000,
                speed_leptons: 18,
                sight_cells: 5,
                armor: ArmorType::Heavy,
                primary_weapon: Some("20mm".into()),
                has_turret: true,
                is_harvester: true,
                is_infantry: false,
                build_ticks: 95,
            },
        );

        let mut buildings = HashMap::new();
        buildings.insert(
            "CNST".into(),
            BuildingDef {
                code: "CNST".into(),
                label: "Const. Yard".into(),
                cost: 3000,
                max_hp: 1000,
                power: 20,
                armor: ArmorType::Concrete,
                primary_weapon: None,
                is_conyard: true,
                is_refinery: false,
                is_barracks: false,
                is_factory: false,
                size_cells: 2,
            },
        );
        buildings.insert(
            "POWR".into(),
            BuildingDef {
                code: "POWR".into(),
                label: "Power Plant".into(),
                cost: 800,
                max_hp: 750,
                power: 200,
                armor: ArmorType::Wood,
                primary_weapon: None,
                is_conyard: false,
                is_refinery: false,
                is_barracks: false,
                is_factory: false,
                size_cells: 2,
            },
        );
        buildings.insert(
            "REFN".into(),
            BuildingDef {
                code: "REFN".into(),
                label: "Ore Refinery".into(),
                cost: 2000,
                max_hp: 1000,
                power: -50,
                armor: ArmorType::Wood,
                primary_weapon: None,
                is_conyard: false,
                is_refinery: true,
                is_barracks: false,
                is_factory: false,
                size_cells: 2,
            },
        );
        buildings.insert(
            "BRKS".into(),
            BuildingDef {
                code: "BRKS".into(),
                label: "Barracks".into(),
                cost: 500,
                max_hp: 500,
                power: -20,
                armor: ArmorType::Steel,
                primary_weapon: None,
                is_conyard: false,
                is_refinery: false,
                is_barracks: true,
                is_factory: false,
                size_cells: 2,
            },
        );
        buildings.insert(
            "WEAP".into(),
            BuildingDef {
                code: "WEAP".into(),
                label: "War Factory".into(),
                cost: 2000,
                max_hp: 1000,
                power: -25,
                armor: ArmorType::Steel,
                primary_weapon: None,
                is_conyard: false,
                is_refinery: false,
                is_barracks: false,
                is_factory: true,
                size_cells: 2,
            },
        );
        buildings.insert(
            "DEFN".into(),
            BuildingDef {
                code: "DEFN".into(),
                label: "Pillbox".into(),
                cost: 500,
                max_hp: 400,
                power: -10,
                armor: ArmorType::Steel,
                primary_weapon: Some("Vulcan2".into()),
                is_conyard: false,
                is_refinery: false,
                is_barracks: false,
                is_factory: false,
                size_cells: 1,
            },
        );

        Self {
            loaded_from_ini: false,
            units,
            buildings,
            weapons,
            warheads,
        }
    }

    /// Overrides defaults with authentic values read from `rules.ini`.
    pub fn from_rules_ini(raw_ini: &[u8]) -> Self {
        let sections = parse_ini_sections(raw_ini);
        let mut db = Self::defaults();
        db.loaded_from_ini = true;

        // Parse weapons & warheads referenced by units/buildings
        let unit_keys: Vec<String> = db.units.keys().cloned().collect();
        for code in unit_keys {
            if !sections.contains_key(&code) {
                continue;
            }
            if let Some(u) = db.units.get_mut(&code) {
                u.cost = parse_ini_int(&sections, &code, "Cost", u.cost).max(50);
                u.max_hp = parse_ini_int(&sections, &code, "Strength", u.max_hp).max(50);
                let ini_speed = parse_ini_int(&sections, &code, "Speed", 5);
                u.speed_leptons = (ini_speed.clamp(2, 14) as i64) * 4;
                u.sight_cells = parse_ini_int(&sections, &code, "Sight", u.sight_cells).clamp(3, 12);
                if let Some(arm) = ini_lookup(&sections, &code, "Armor") {
                    u.armor = ArmorType::from_ini(arm);
                }
                if let Some(primary) = ini_lookup(&sections, &code, "Primary") {
                    let pname = primary.to_string();
                    if sections.contains_key(&pname) {
                        u.primary_weapon = Some(pname.clone());
                        let wh_name = ini_lookup(&sections, &pname, "Warhead")
                            .unwrap_or("AP")
                            .to_string();
                        if let Some(wh_verses) = ini_lookup(&sections, &wh_name, "Verses") {
                            db.warheads.insert(
                                wh_name.clone(),
                                WarheadDef {
                                    verses_pct: parse_verses(wh_verses),
                                },
                            );
                        }
                        let dmg = parse_ini_int(&sections, &pname, "Damage", 40).max(5);
                        let rof = parse_ini_int(&sections, &pname, "ROF", 40).clamp(6, 180) as u32;
                        let rng = parse_ini_range_leptons(&sections, &pname, "Range", 50);
                        db.weapons.insert(
                            pname.clone(),
                            WeaponDef {
                                name: pname,
                                damage: dmg,
                                rof_ticks: rof,
                                range_leptons: rng,
                                warhead: wh_name,
                            },
                        );
                    }
                }
            }
        }

        // Map generic building codes to RA2 Allied section names to pull real costs/power/HP
        let building_map = [
            ("CNST", "GACNST"),
            ("POWR", "GAPOWR"),
            ("REFN", "GAREFN"),
            ("BRKS", "GAPILE"),
            ("WEAP", "GAWEAP"),
            ("DEFN", "GAPILL"),
        ];
        for (sim_code, ini_sec) in building_map {
            if !sections.contains_key(ini_sec) {
                continue;
            }
            if let Some(b) = db.buildings.get_mut(sim_code) {
                b.cost = parse_ini_int(&sections, ini_sec, "Cost", b.cost).max(100);
                b.max_hp = parse_ini_int(&sections, ini_sec, "Strength", b.max_hp).max(100);
                b.power = parse_ini_int(&sections, ini_sec, "Power", b.power);
                if let Some(arm) = ini_lookup(&sections, ini_sec, "Armor") {
                    b.armor = ArmorType::from_ini(arm);
                }
            }
        }

        db
    }

    pub fn load_from_asset_dir(asset_dir: &str) -> Self {
        let root = Path::new(asset_dir);
        let Some(ra2_path) = find_file_ci(root, "ra2.mix") else {
            return Self::defaults();
        };
        let Ok((mut ra2_file, ra2_mix)) = MixArchive::open_file(&ra2_path) else {
            return Self::defaults();
        };
        let Some(local_entry) = ra2_mix.find_by_name("local.mix") else {
            return Self::defaults();
        };
        let local_base = ra2_mix.body_offset + local_entry.offset;
        let Ok(local_mix) = MixArchive::parse_from_reader(&mut ra2_file, local_base, local_entry.size) else {
            return Self::defaults();
        };
        let Some(rules_entry) = local_mix.find_by_name("rules.ini") else {
            return Self::defaults();
        };
        match local_mix.read_entry_bytes(&mut ra2_file, local_base, rules_entry) {
            Ok(bytes) => Self::from_rules_ini(&bytes),
            Err(_) => Self::defaults(),
        }
    }

    /// Computes integer damage scaled by Warhead vs Armor `[Verses]` matrix.
    pub fn compute_damage(&self, weapon_name: &str, armor: ArmorType) -> i32 {
        let Some(w) = self.weapons.get(weapon_name) else {
            return 10;
        };
        let pct = self
            .warheads
            .get(&w.warhead)
            .map(|wh| wh.verses_pct[armor as usize])
            .unwrap_or(100);
        ((w.damage * pct) / 100).max(1)
    }
}

// ---------------------------------------------------------------------------
// Simulation Entities & Commands
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellKind {
    Clear = 0,
    Ore = 1,
    Gem = 2,
    Rock = 3,
    Water = 4,
}

#[derive(Debug, Clone, Copy)]
pub struct GridCell {
    pub kind: CellKind,
    pub ore_amount: i32,
    pub blocked_by_building: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum UnitOrder {
    Idle,
    Move { tx: i64, ty: i64 },
    AttackUnit { target_id: u32 },
    AttackBuilding { target_id: u32 },
    AttackMove { tx: i64, ty: i64 },
    Harvest,
    ReturnOre,
}

#[derive(Debug, Clone)]
pub struct Unit {
    pub id: u32,
    pub owner: u8, // 0 = Player (Allies), 1 = AI (Soviet)
    pub code: String,
    pub x: i64, // leptons
    pub y: i64, // leptons
    pub hp: i32,
    pub max_hp: i32,
    pub facing: i32,        // 0..31
    pub turret_facing: i32, // 0..31
    pub reload_ticks: u32,
    pub ore_cargo: i32,
    pub hit_flash: u8,
    pub order: UnitOrder,
    pub path: Vec<(i32, i32)>,
}

#[derive(Debug, Clone)]
pub struct Building {
    pub id: u32,
    pub owner: u8,
    pub code: String,
    pub cell_x: i32,
    pub cell_y: i32,
    pub size: i32,
    pub hp: i32,
    pub max_hp: i32,
    pub reload_ticks: u32,
    pub hit_flash: u8,
}

impl Building {
    fn center_leptons(&self) -> (i64, i64) {
        let half = (self.size as i64 * LEPTONS_PER_CELL) / 2;
        (
            self.cell_x as i64 * LEPTONS_PER_CELL + half,
            self.cell_y as i64 * LEPTONS_PER_CELL + half,
        )
    }
}

#[derive(Debug, Clone)]
pub struct Projectile {
    pub owner: u8,
    pub x: i64,
    pub y: i64,
    pub tx: i64,
    pub ty: i64,
    pub speed: i64,
    pub weapon: String,
    pub target_unit: Option<u32>,
    pub target_building: Option<u32>,
    pub ttl: u32,
}

#[derive(Debug, Clone)]
pub struct ExplosionFx {
    pub x: i64,
    pub y: i64,
    pub age: u8,
    pub max_age: u8,
    pub radius_leptons: i64,
}

#[derive(Debug, Clone)]
pub struct ProdItem {
    pub code: String,
    pub ticks_left: u32,
    pub total_ticks: u32,
}

#[derive(Debug, Clone)]
pub struct PlayerState {
    pub credits: i32,
    pub power_out: i32,
    pub power_in: i32,
    pub infantry_queue: Option<ProdItem>,
    pub vehicle_queue: Option<ProdItem>,
    pub ai_timer: u32,
    pub ai_wave: u32,
}

impl PlayerState {
    fn power_factor_pct(&self) -> i32 {
        if self.power_out >= self.power_in {
            100
        } else {
            50
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum SimCommand {
    Move { unit_ids: Vec<u32>, cell_x: i32, cell_y: i32 },
    AttackMove { unit_ids: Vec<u32>, cell_x: i32, cell_y: i32 },
    AttackTarget { unit_ids: Vec<u32>, target_id: u32, is_building: bool },
    Harvest { unit_ids: Vec<u32> },
    Stop { unit_ids: Vec<u32> },
    Train { code: String },
    Build { code: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct SelectedUnitInfo {
    pub id: u32,
    pub code: String,
    pub label: String,
    pub hp: i32,
    pub max_hp: i32,
    pub owner: u8,
    pub armor: String,
    pub weapon: String,
    pub ore_cargo: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct SimSnapshot {
    pub tick: u32,
    pub state_hash: String,
    pub rules_loaded: bool,
    pub map_width: i32,
    pub map_height: i32,
    pub credits: i32,
    pub power_out: i32,
    pub power_in: i32,
    pub player_units: usize,
    pub player_buildings: usize,
    pub ai_units: usize,
    pub ai_buildings: usize,
    pub ai_credits: i32,
    pub winner: Option<u8>,
    pub infantry_prod: Option<String>,
    pub vehicle_prod: Option<String>,
    pub infantry_pct: i32,
    pub vehicle_pct: i32,
    pub units_summary: Vec<SelectedUnitInfo>,
}

// ---------------------------------------------------------------------------
// Integer Octile A* Pathfinder
// ---------------------------------------------------------------------------

#[derive(Eq, PartialEq)]
struct AStarNode {
    f_score: i32,
    g_score: i32,
    cx: i32,
    cy: i32,
}

impl Ord for AStarNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f_score
            .cmp(&self.f_score)
            .then_with(|| other.g_score.cmp(&self.g_score))
            .then_with(|| self.cy.cmp(&other.cy))
            .then_with(|| self.cx.cmp(&other.cx))
    }
}

impl PartialOrd for AStarNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn octile_h(ax: i32, ay: i32, bx: i32, by: i32) -> i32 {
    let dx = (ax - bx).abs();
    let dy = (ay - by).abs();
    let lo = dx.min(dy);
    let hi = dx.max(dy);
    lo * 14 + (hi - lo) * 10
}

// ---------------------------------------------------------------------------
// Simulation World
// ---------------------------------------------------------------------------

pub struct Simulation {
    pub rules: RulesDb,
    pub width: i32,
    pub height: i32,
    pub tick: u32,
    pub grid: Vec<GridCell>,
    pub units: Vec<Unit>,
    pub buildings: Vec<Building>,
    pub projectiles: Vec<Projectile>,
    pub explosions: Vec<ExplosionFx>,
    pub players: [PlayerState; 2],
    pub next_id: u32,
    pub winner: Option<u8>,
    rng: SplitMix64,
}

impl Simulation {
    pub fn new_skirmish(rules: RulesDb, width: i32, height: i32, seed: u64) -> Self {
        let w = width.clamp(24, 64);
        let h = height.clamp(16, 48);
        let mut grid = vec![
            GridCell {
                kind: CellKind::Clear,
                ore_amount: 0,
                blocked_by_building: false,
            };
            (w * h) as usize
        ];

        // Symmetric rock ridges for tactical A* chokepoints + ore fields near both bases
        let mut set_cell = |cx: i32, cy: i32, kind: CellKind, ore: i32| {
            if cx >= 0 && cy >= 0 && cx < w && cy < h {
                let c = &mut grid[(cy * w + cx) as usize];
                c.kind = kind;
                c.ore_amount = ore;
            }
        };

        // Central rock ridge with gap
        let mid_x = w / 2;
        let mid_y = h / 2;
        for dy in -3i32..=3 {
            if dy.abs() >= 2 {
                set_cell(mid_x - 1, mid_y + dy, CellKind::Rock, 0);
                set_cell(mid_x, mid_y + dy, CellKind::Rock, 0);
            }
        }
        // Corner water pond symmetrically
        for dx in 0..3 {
            for dy in 0..2 {
                set_cell(mid_x - 5 + dx, 2 + dy, CellKind::Water, 0);
                set_cell(mid_x + 3 + dx, h - 4 + dy, CellKind::Water, 0);
            }
        }

        // Rich ore fields near player (top-left) and AI (bottom-right) + center gems
        for dy in -2..=2 {
            for dx in -2..=2 {
                if dx * dx + dy * dy <= 5 {
                    set_cell(5 + dx, h - 6 + dy, CellKind::Ore, 800);
                    set_cell(w - 6 + dx, 5 + dy, CellKind::Ore, 800);
                }
            }
        }
        for dy in -1..=1 {
            for dx in -1..=1 {
                set_cell(mid_x + dx, mid_y + dy, CellKind::Gem, 1400);
            }
        }

        let mut sim = Self {
            rules,
            width: w,
            height: h,
            tick: 0,
            grid,
            units: Vec::new(),
            buildings: Vec::new(),
            projectiles: Vec::new(),
            explosions: Vec::new(),
            players: [
                PlayerState {
                    credits: 6000,
                    power_out: 0,
                    power_in: 0,
                    infantry_queue: None,
                    vehicle_queue: None,
                    ai_timer: 0,
                    ai_wave: 0,
                },
                PlayerState {
                    credits: 6000,
                    power_out: 0,
                    power_in: 0,
                    infantry_queue: None,
                    vehicle_queue: None,
                    ai_timer: 45,
                    ai_wave: 0,
                },
            ],
            next_id: 1,
            winner: None,
            rng: SplitMix64::new(seed),
        };

        // Player starting base (Allies, left side)
        sim.spawn_building(0, "CNST", 2, 4);
        sim.spawn_building(0, "POWR", 5, 4);
        sim.spawn_building(0, "REFN", 2, 7);
        sim.spawn_building(0, "BRKS", 5, 7);
        sim.spawn_building(0, "WEAP", 8, 5);
        sim.spawn_unit(0, "CMIN", 4, h - 8);
        sim.spawn_unit(0, "MTNK", 11, 6);
        sim.spawn_unit(0, "MTNK", 11, 8);
        sim.spawn_unit(0, "E1", 9, 9);
        sim.spawn_unit(0, "E1", 10, 9);

        // AI starting base (Soviet, right side)
        sim.spawn_building(1, "CNST", w - 4, h - 6);
        sim.spawn_building(1, "POWR", w - 7, h - 6);
        sim.spawn_building(1, "REFN", w - 4, h - 9);
        sim.spawn_building(1, "BRKS", w - 7, h - 9);
        sim.spawn_building(1, "WEAP", w - 10, h - 7);
        sim.spawn_unit(1, "HARV", w - 6, 7);
        sim.spawn_unit(1, "HTNK", w - 12, h - 8);
        sim.spawn_unit(1, "HTNK", w - 12, h - 10);
        sim.spawn_unit(1, "E2", w - 10, h - 11);
        sim.spawn_unit(1, "E2", w - 11, h - 11);

        sim.recompute_power();
        sim
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        id
    }

    #[inline]
    fn cell_idx(&self, cx: i32, cy: i32) -> Option<usize> {
        if cx >= 0 && cy >= 0 && cx < self.width && cy < self.height {
            Some((cy * self.width + cx) as usize)
        } else {
            None
        }
    }

    fn is_passable(&self, cx: i32, cy: i32) -> bool {
        let Some(idx) = self.cell_idx(cx, cy) else {
            return false;
        };
        let c = self.grid[idx];
        !c.blocked_by_building && c.kind != CellKind::Rock && c.kind != CellKind::Water
    }

    fn mark_building_footprint(&mut self, cx: i32, cy: i32, size: i32, blocked: bool) {
        for dy in 0..size {
            for dx in 0..size {
                if let Some(idx) = self.cell_idx(cx + dx, cy + dy) {
                    self.grid[idx].blocked_by_building = blocked;
                }
            }
        }
    }

    pub fn spawn_building(&mut self, owner: u8, code: &str, cx: i32, cy: i32) -> Option<u32> {
        let def = self.rules.buildings.get(code)?.clone();
        let id = self.alloc_id();
        self.mark_building_footprint(cx, cy, def.size_cells, true);
        self.buildings.push(Building {
            id,
            owner,
            code: def.code,
            cell_x: cx,
            cell_y: cy,
            size: def.size_cells,
            hp: def.max_hp,
            max_hp: def.max_hp,
            reload_ticks: 0,
            hit_flash: 0,
        });
        Some(id)
    }

    pub fn spawn_unit(&mut self, owner: u8, code: &str, cx: i32, cy: i32) -> Option<u32> {
        let def = self.rules.units.get(code)?.clone();
        let id = self.alloc_id();
        let order = if def.is_harvester {
            UnitOrder::Harvest
        } else {
            UnitOrder::Idle
        };
        self.units.push(Unit {
            id,
            owner,
            code: def.code,
            x: cx as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL / 2,
            y: cy as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL / 2,
            hp: def.max_hp,
            max_hp: def.max_hp,
            facing: if owner == 0 { 8 } else { 24 },
            turret_facing: if owner == 0 { 8 } else { 24 },
            reload_ticks: 0,
            ore_cargo: 0,
            hit_flash: 0,
            order,
            path: Vec::new(),
        });
        Some(id)
    }

    pub fn recompute_power(&mut self) {
        for p in 0..2 {
            self.players[p].power_out = 0;
            self.players[p].power_in = 0;
        }
        for b in &self.buildings {
            if let Some(def) = self.rules.buildings.get(&b.code) {
                let ps = &mut self.players[b.owner as usize];
                if def.power >= 0 {
                    ps.power_out += def.power;
                } else {
                    ps.power_in += -def.power;
                }
            }
        }
    }

    /// Bounded integer A* returning list of `(cx, cy)` waypoints excluding start.
    pub fn find_path(&self, sx: i32, sy: i32, gx: i32, gy: i32) -> Vec<(i32, i32)> {
        let start = (sx.clamp(0, self.width - 1), sy.clamp(0, self.height - 1));
        let goal = (gx.clamp(0, self.width - 1), gy.clamp(0, self.height - 1));
        if start == goal {
            return Vec::new();
        }

        let total = (self.width * self.height) as usize;
        let mut g_best = vec![i32::MAX; total];
        let mut came_from = vec![-1i32; total];
        let mut open = BinaryHeap::new();

        let s_idx = (start.1 * self.width + start.0) as usize;
        g_best[s_idx] = 0;
        open.push(AStarNode {
            f_score: octile_h(start.0, start.1, goal.0, goal.1),
            g_score: 0,
            cx: start.0,
            cy: start.1,
        });

        let dirs = [
            (1, 0, 10), (-1, 0, 10), (0, 1, 10), (0, -1, 10),
            (1, 1, 14), (-1, 1, 14), (1, -1, 14), (-1, -1, 14),
        ];

        let mut best_node = start;
        let mut best_h = octile_h(start.0, start.1, goal.0, goal.1);
        let mut pops = 0usize;

        while let Some(cur) = open.pop() {
            if (cur.cx, cur.cy) == goal {
                best_node = goal;
                break;
            }
            pops += 1;
            if pops > MAX_ASTAR_EXPANSIONS {
                break;
            }
            let c_idx = (cur.cy * self.width + cur.cx) as usize;
            if cur.g_score > g_best[c_idx] {
                continue;
            }

            for &(dx, dy, cost) in &dirs {
                let nx = cur.cx + dx;
                let ny = cur.cy + dy;
                if nx < 0 || ny < 0 || nx >= self.width || ny >= self.height {
                    continue;
                }
                if (nx, ny) != goal && !self.is_passable(nx, ny) {
                    continue;
                }
                let n_idx = (ny * self.width + nx) as usize;
                let ng = cur.g_score + cost;
                if ng < g_best[n_idx] {
                    g_best[n_idx] = ng;
                    came_from[n_idx] = c_idx as i32;
                    let h = octile_h(nx, ny, goal.0, goal.1);
                    if h < best_h {
                        best_h = h;
                        best_node = (nx, ny);
                    }
                    open.push(AStarNode {
                        f_score: ng + h,
                        g_score: ng,
                        cx: nx,
                        cy: ny,
                    });
                }
            }
        }

        let mut path = Vec::new();
        let mut curr = (best_node.1 * self.width + best_node.0) as i32;
        let start_flat = s_idx as i32;
        while curr != start_flat && curr >= 0 {
            let cy = curr / self.width;
            let cx = curr % self.width;
            path.push((cx, cy));
            curr = came_from[curr as usize];
        }
        path.reverse();
        path
    }

    pub fn apply_command(&mut self, owner: u8, cmd: SimCommand) -> bool {
        match cmd {
            SimCommand::Move { unit_ids, cell_x, cell_y } => {
                let tx = cell_x.clamp(0, self.width - 1) as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL / 2;
                let ty = cell_y.clamp(0, self.height - 1) as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL / 2;
                let mut paths = Vec::new();
                for uid in &unit_ids {
                    if let Some(u) = self.units.iter().find(|u| u.id == *uid && u.owner == owner) {
                        let p = self.find_path(
                            (u.x / LEPTONS_PER_CELL) as i32,
                            (u.y / LEPTONS_PER_CELL) as i32,
                            cell_x,
                            cell_y,
                        );
                        paths.push((*uid, p));
                    }
                }
                for (uid, p) in paths {
                    if let Some(u) = self.units.iter_mut().find(|u| u.id == uid) {
                        u.order = UnitOrder::Move { tx, ty };
                        u.path = p;
                    }
                }
                true
            }
            SimCommand::AttackMove { unit_ids, cell_x, cell_y } => {
                let tx = cell_x.clamp(0, self.width - 1) as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL / 2;
                let ty = cell_y.clamp(0, self.height - 1) as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL / 2;
                let mut paths = Vec::new();
                for uid in &unit_ids {
                    if let Some(u) = self.units.iter().find(|u| u.id == *uid && u.owner == owner) {
                        let p = self.find_path(
                            (u.x / LEPTONS_PER_CELL) as i32,
                            (u.y / LEPTONS_PER_CELL) as i32,
                            cell_x,
                            cell_y,
                        );
                        paths.push((*uid, p));
                    }
                }
                for (uid, p) in paths {
                    if let Some(u) = self.units.iter_mut().find(|u| u.id == uid) {
                        u.order = UnitOrder::AttackMove { tx, ty };
                        u.path = p;
                    }
                }
                true
            }
            SimCommand::AttackTarget { unit_ids, target_id, is_building } => {
                for uid in unit_ids {
                    if let Some(u) = self.units.iter_mut().find(|u| u.id == uid && u.owner == owner) {
                        u.order = if is_building {
                            UnitOrder::AttackBuilding { target_id }
                        } else {
                            UnitOrder::AttackUnit { target_id }
                        };
                        u.path.clear();
                    }
                }
                true
            }
            SimCommand::Harvest { unit_ids } => {
                for uid in unit_ids {
                    if let Some(u) = self.units.iter_mut().find(|u| u.id == uid && u.owner == owner) {
                        u.order = UnitOrder::Harvest;
                        u.path.clear();
                    }
                }
                true
            }
            SimCommand::Stop { unit_ids } => {
                for uid in unit_ids {
                    if let Some(u) = self.units.iter_mut().find(|u| u.id == uid && u.owner == owner) {
                        u.order = UnitOrder::Idle;
                        u.path.clear();
                    }
                }
                true
            }
            SimCommand::Train { code } => self.queue_unit(owner, &code),
            SimCommand::Build { code } => self.try_place_building(owner, &code),
        }
    }

    pub fn queue_unit(&mut self, owner: u8, code: &str) -> bool {
        let Some(def) = self.rules.units.get(code).cloned() else {
            return false;
        };
        let has_prod_building = self.buildings.iter().any(|b| {
            if b.owner != owner {
                return false;
            }
            self.rules
                .buildings
                .get(&b.code)
                .map(|bd| if def.is_infantry { bd.is_barracks } else { bd.is_factory })
                .unwrap_or(false)
        });
        if !has_prod_building {
            return false;
        }
        let ps = &mut self.players[owner as usize];
        if ps.credits < def.cost {
            return false;
        }
        let slot = if def.is_infantry {
            &mut ps.infantry_queue
        } else {
            &mut ps.vehicle_queue
        };
        if slot.is_some() {
            return false;
        }
        ps.credits -= def.cost;
        *slot = Some(ProdItem {
            code: def.code,
            ticks_left: def.build_ticks,
            total_ticks: def.build_ticks,
        });
        true
    }

    pub fn try_place_building(&mut self, owner: u8, code: &str) -> bool {
        let Some(def) = self.rules.buildings.get(code).cloned() else {
            return false;
        };
        let has_conyard = self.buildings.iter().any(|b| {
            b.owner == owner
                && self
                    .rules
                    .buildings
                    .get(&b.code)
                    .map(|bd| bd.is_conyard)
                    .unwrap_or(false)
        });
        if !has_conyard || self.players[owner as usize].credits < def.cost {
            return false;
        }

        // Find free build slot near owner's Construction Yard deterministically
        let anchor = self
            .buildings
            .iter()
            .find(|b| b.owner == owner && b.code == "CNST")
            .map(|b| (b.cell_x, b.cell_y))
            .unwrap_or((4, 4));

        for rad in 2..12 {
            for dy in -rad..=rad {
                for dx in -rad..=rad {
                    let cx = anchor.0 + dx;
                    let cy = anchor.1 + dy;
                    if cx < 1 || cy < 1 || cx + def.size_cells >= self.width - 1 || cy + def.size_cells >= self.height - 1 {
                        continue;
                    }
                    let mut free = true;
                    for by in 0..def.size_cells {
                        for bx in 0..def.size_cells {
                            if !self.is_passable(cx + bx, cy + by) {
                                free = false;
                            }
                        }
                    }
                    if free {
                        self.players[owner as usize].credits -= def.cost;
                        self.spawn_building(owner, code, cx, cy);
                        self.recompute_power();
                        return true;
                    }
                }
            }
        }
        false
    }

    fn nearest_ore_cell(&self, ux: i64, uy: i64) -> Option<(i32, i32)> {
        let ucx = (ux / LEPTONS_PER_CELL) as i32;
        let ucy = (uy / LEPTONS_PER_CELL) as i32;
        let mut best: Option<((i32, i32), i32)> = None;
        for cy in 0..self.height {
            for cx in 0..self.width {
                let c = self.grid[(cy * self.width + cx) as usize];
                if (c.kind == CellKind::Ore || c.kind == CellKind::Gem) && c.ore_amount > 0 {
                    let d = (cx - ucx).abs() + (cy - ucy).abs();
                    if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                        best = Some(((cx, cy), d));
                    }
                }
            }
        }
        best.map(|(p, _)| p)
    }

    fn nearest_refinery(&self, owner: u8, ux: i64, uy: i64) -> Option<(i32, i32)> {
        let mut best: Option<((i32, i32), i64)> = None;
        for b in &self.buildings {
            if b.owner != owner {
                continue;
            }
            let is_ref = self
                .rules
                .buildings
                .get(&b.code)
                .map(|d| d.is_refinery)
                .unwrap_or(false);
            if !is_ref {
                continue;
            }
            let (bx, by) = b.center_leptons();
            let d = (bx - ux).abs() + (by - uy).abs();
            if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                best = Some(((b.cell_x + 1, b.cell_y + b.size), d));
            }
        }
        best.map(|(p, _)| p)
    }

    fn step_production(&mut self) {
        let mut spawns: Vec<(u8, String, i32, i32)> = Vec::new();
        for owner in 0..2u8 {
            let eff = self.players[owner as usize].power_factor_pct();
            let dec = if eff >= 100 { 2 } else { 1 }; // scaled: base build_ticks * 2 effectively

            for is_inf in [true, false] {
                let completed_code = {
                    let ps = &mut self.players[owner as usize];
                    let q = if is_inf {
                        &mut ps.infantry_queue
                    } else {
                        &mut ps.vehicle_queue
                    };
                    if let Some(item) = q.as_mut() {
                        if item.ticks_left <= dec {
                            let c = item.code.clone();
                            *q = None;
                            Some(c)
                        } else {
                            item.ticks_left -= dec;
                            None
                        }
                    } else {
                        None
                    }
                };
                if let Some(code) = completed_code {
                    let spawn_pos = self
                        .buildings
                        .iter()
                        .find(|b| {
                            b.owner == owner
                                && self
                                    .rules
                                    .buildings
                                    .get(&b.code)
                                    .map(|d| if is_inf { d.is_barracks } else { d.is_factory })
                                    .unwrap_or(false)
                        })
                        .map(|b| (b.cell_x + b.size, b.cell_y + b.size / 2))
                        .unwrap_or((4, 4));
                    spawns.push((owner, code, spawn_pos.0.clamp(1, self.width - 2), spawn_pos.1.clamp(1, self.height - 2)));
                }
            }
        }
        for (owner, code, cx, cy) in spawns {
            self.spawn_unit(owner, &code, cx, cy);
        }
    }

    fn step_ai(&mut self) {
        if self.winner.is_some() {
            return;
        }
        if self.players[1].ai_timer > 0 {
            self.players[1].ai_timer -= 1;
            return;
        }
        self.players[1].ai_timer = 35;

        let ai_power_ok = self.players[1].power_out >= self.players[1].power_in + 20;
        let has_ref = self.buildings.iter().any(|b| b.owner == 1 && b.code == "REFN");
        let has_brks = self.buildings.iter().any(|b| b.owner == 1 && b.code == "BRKS");
        let has_weap = self.buildings.iter().any(|b| b.owner == 1 && b.code == "WEAP");
        let has_def = self.buildings.iter().any(|b| b.owner == 1 && b.code == "DEFN");

        if !ai_power_ok {
            let _ = self.try_place_building(1, "POWR");
        } else if !has_ref {
            let _ = self.try_place_building(1, "REFN");
        } else if !has_brks {
            let _ = self.try_place_building(1, "BRKS");
        } else if !has_weap {
            let _ = self.try_place_building(1, "WEAP");
        } else if !has_def && self.players[1].credits > 1800 {
            let _ = self.try_place_building(1, "DEFN");
        }

        let ai_harv = self.units.iter().filter(|u| u.owner == 1 && u.code == "HARV").count();
        let ai_tanks = self.units.iter().filter(|u| u.owner == 1 && u.code == "HTNK").count();
        if has_ref && ai_harv < 2 && self.players[1].credits >= 1400 {
            let _ = self.queue_unit(1, "HARV");
        } else if has_weap && ai_tanks < 6 {
            let _ = self.queue_unit(1, "HTNK");
        }
        if has_brks {
            let _ = self.queue_unit(1, "E2");
        }

        // Launch attack wave once 4+ idle combat units gather
        let idle_combat: Vec<u32> = self
            .units
            .iter()
            .filter(|u| u.owner == 1 && u.code != "HARV" && matches!(u.order, UnitOrder::Idle))
            .map(|u| u.id)
            .collect();
        if idle_combat.len() >= 4 {
            let p0_bcount = self.buildings.iter().filter(|b| b.owner == 0).count();
            let target_opt = if p0_bcount > 0 {
                let pick = self.rng.range_usize(p0_bcount);
                self.buildings
                    .iter()
                    .filter(|b| b.owner == 0)
                    .nth(pick)
                    .map(|b| (b.cell_x, b.cell_y))
            } else {
                None
            };
            if let Some((tx, ty)) = target_opt {
                self.players[1].ai_wave += 1;
                self.apply_command(
                    1,
                    SimCommand::AttackMove {
                        unit_ids: idle_combat,
                        cell_x: tx,
                        cell_y: ty,
                    },
                );
            }
        }
    }

    pub fn step(&mut self) {
        if self.winner.is_some() {
            return;
        }
        self.tick = self.tick.wrapping_add(1);

        // 1. Production queues & Skirmish AI
        self.step_production();
        self.step_ai();

        // 2. Unit movement, harvesting, targeting, firing
        let unit_count = self.units.len();
        let mut new_projectiles: Vec<Projectile> = Vec::new();
        let mut ore_deposits: Vec<(u8, i32)> = Vec::new();
        let mut ore_mines: Vec<(usize, i32)> = Vec::new();

        // Snapshot minimal enemy positions for deterministic targeting without borrow conflicts
        let enemy_units: Vec<(u32, u8, i64, i64)> =
            self.units.iter().map(|u| (u.id, u.owner, u.x, u.y)).collect();
        let enemy_buildings: Vec<(u32, u8, i64, i64)> = self
            .buildings
            .iter()
            .map(|b| {
                let (bx, by) = b.center_leptons();
                (b.id, b.owner, bx, by)
            })
            .collect();

        let mut path_requests: Vec<(u32, i32, i32)> = Vec::new();

        let map_max_x = self.width as i64 * LEPTONS_PER_CELL - 64;
        let map_max_y = self.height as i64 * LEPTONS_PER_CELL - 64;

        for i in 0..unit_count {
            let (snap_owner, snap_x, snap_y, snap_order) = {
                let su = &self.units[i];
                (su.owner, su.x, su.y, su.order)
            };
            let (snap_cell_idx, snap_on_ore, snap_nearest_ore, snap_nearest_ref) = match snap_order {
                UnitOrder::Harvest => {
                    let ucx = (snap_x / LEPTONS_PER_CELL) as i32;
                    let ucy = (snap_y / LEPTONS_PER_CELL) as i32;
                    let cidx = self.cell_idx(ucx, ucy);
                    let on_ore = cidx
                        .map(|idx| {
                            let c = self.grid[idx];
                            (c.kind == CellKind::Ore || c.kind == CellKind::Gem) && c.ore_amount > 0
                        })
                        .unwrap_or(false);
                    let near_ore = self.nearest_ore_cell(snap_x, snap_y);
                    (cidx, on_ore, near_ore, None)
                }
                UnitOrder::ReturnOre => (None, false, None, self.nearest_refinery(snap_owner, snap_x, snap_y)),
                _ => (None, false, None, None),
            };

            let u = &mut self.units[i];
            if u.reload_ticks > 0 {
                u.reload_ticks -= 1;
            }
            if u.hit_flash > 0 {
                u.hit_flash -= 1;
            }

            let Some(def) = self.rules.units.get(&u.code).cloned() else {
                continue;
            };

            // Auto-acquire nearby enemy for Idle / AttackMove / armed units
            let mut fire_target: Option<(Option<u32>, Option<u32>, i64, i64)> = None;
            if let Some(ref wname) = def.primary_weapon {
                if let Some(wdef) = self.rules.weapons.get(wname) {
                    let rng = wdef.range_leptons;
                    let mut best_d = rng + 1;

                    // Respect explicit targets first
                    match u.order {
                        UnitOrder::AttackUnit { target_id } => {
                            if let Some(&(_, ow, ex, ey)) = enemy_units.iter().find(|e| e.0 == target_id && e.1 != u.owner) {
                                let _ = ow;
                                let d = isqrt64((ex - u.x) * (ex - u.x) + (ey - u.y) * (ey - u.y));
                                if d <= rng {
                                    fire_target = Some((Some(target_id), None, ex, ey));
                                } else {
                                    let step_d = d.max(1);
                                    u.x += ((ex - u.x) * def.speed_leptons) / step_d;
                                    u.y += ((ey - u.y) * def.speed_leptons) / step_d;
                                    u.facing = step_facing(u.facing, vector_to_dir32(ex - u.x, ey - u.y), 3);
                                }
                            } else {
                                u.order = UnitOrder::Idle;
                            }
                        }
                        UnitOrder::AttackBuilding { target_id } => {
                            if let Some(&(_, _, ex, ey)) = enemy_buildings.iter().find(|e| e.0 == target_id && e.1 != u.owner) {
                                let d = isqrt64((ex - u.x) * (ex - u.x) + (ey - u.y) * (ey - u.y));
                                if d <= rng {
                                    fire_target = Some((None, Some(target_id), ex, ey));
                                } else {
                                    let step_d = d.max(1);
                                    u.x += ((ex - u.x) * def.speed_leptons) / step_d;
                                    u.y += ((ey - u.y) * def.speed_leptons) / step_d;
                                    u.facing = step_facing(u.facing, vector_to_dir32(ex - u.x, ey - u.y), 3);
                                }
                            } else {
                                u.order = UnitOrder::Idle;
                            }
                        }
                        _ => {
                            for &(eid, ow, ex, ey) in &enemy_units {
                                if ow == u.owner {
                                    continue;
                                }
                                let d = isqrt64((ex - u.x) * (ex - u.x) + (ey - u.y) * (ey - u.y));
                                if d < best_d {
                                    best_d = d;
                                    fire_target = Some((Some(eid), None, ex, ey));
                                }
                            }
                            if fire_target.is_none() {
                                for &(bid, ow, bx, by) in &enemy_buildings {
                                    if ow == u.owner {
                                        continue;
                                    }
                                    let d = isqrt64((bx - u.x) * (bx - u.x) + (by - u.y) * (by - u.y));
                                    if d < best_d {
                                        best_d = d;
                                        fire_target = Some((None, Some(bid), bx, by));
                                    }
                                }
                            }
                        }
                    }

                    if let Some((tu, tb, tx, ty)) = fire_target {
                        let desired = vector_to_dir32(tx - u.x, ty - u.y);
                        if def.has_turret {
                            u.turret_facing = step_facing(u.turret_facing, desired, 4);
                        } else {
                            u.facing = step_facing(u.facing, desired, 4);
                            u.turret_facing = u.facing;
                        }
                        if u.reload_ticks == 0 {
                            u.reload_ticks = wdef.rof_ticks;
                            new_projectiles.push(Projectile {
                                owner: u.owner,
                                x: u.x,
                                y: u.y,
                                tx,
                                ty,
                                speed: 120,
                                weapon: wname.clone(),
                                target_unit: tu,
                                target_building: tb,
                                ttl: 30,
                            });
                        }
                    }
                }
            }

            // Follow movement / harvest state when not holding to shoot in AttackMove
            let hold_to_shoot = fire_target.is_some() && matches!(u.order, UnitOrder::AttackMove { .. });
            if !hold_to_shoot {
                match u.order {
                    UnitOrder::Move { tx, ty } | UnitOrder::AttackMove { tx, ty } => {
                        let (wx, wy) = if let Some(&(pcx, pcy)) = u.path.first() {
                            (
                                pcx as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL / 2,
                                pcy as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL / 2,
                            )
                        } else {
                            (tx, ty)
                        };
                        let dx = wx - u.x;
                        let dy = wy - u.y;
                        let d = isqrt64(dx * dx + dy * dy);
                        if d <= def.speed_leptons {
                            u.x = wx;
                            u.y = wy;
                            if !u.path.is_empty() {
                                u.path.remove(0);
                            } else {
                                u.order = UnitOrder::Idle;
                            }
                        } else {
                            u.x += (dx * def.speed_leptons) / d;
                            u.y += (dy * def.speed_leptons) / d;
                            u.facing = step_facing(u.facing, vector_to_dir32(dx, dy), 3);
                            if !def.has_turret {
                                u.turret_facing = u.facing;
                            }
                        }
                    }
                    UnitOrder::Harvest => {
                        if u.ore_cargo >= 350 {
                            u.order = UnitOrder::ReturnOre;
                            u.path.clear();
                        } else if snap_on_ore {
                            let mine_amt = 20;
                            if let Some(idx) = snap_cell_idx {
                                ore_mines.push((idx, mine_amt));
                                u.ore_cargo += mine_amt;
                            }
                        } else if let Some(&(pcx, pcy)) = u.path.first() {
                            let wx = pcx as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL / 2;
                            let wy = pcy as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL / 2;
                            let dx = wx - u.x;
                            let dy = wy - u.y;
                            let d = isqrt64(dx * dx + dy * dy);
                            if d <= def.speed_leptons {
                                u.x = wx;
                                u.y = wy;
                                u.path.remove(0);
                            } else {
                                u.x += (dx * def.speed_leptons) / d;
                                u.y += (dy * def.speed_leptons) / d;
                                u.facing = step_facing(u.facing, vector_to_dir32(dx, dy), 3);
                            }
                        } else if let Some((ocx, ocy)) = snap_nearest_ore {
                            path_requests.push((u.id, ocx, ocy));
                        }
                    }
                    UnitOrder::ReturnOre => {
                        if let Some((rcx, rcy)) = snap_nearest_ref {
                            let wx = rcx as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL / 2;
                            let wy = rcy as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL / 2;
                            let d = isqrt64((wx - u.x) * (wx - u.x) + (wy - u.y) * (wy - u.y));
                            if d <= LEPTONS_PER_CELL * 3 / 2 {
                                ore_deposits.push((u.owner, u.ore_cargo));
                                u.ore_cargo = 0;
                                u.order = UnitOrder::Harvest;
                                u.path.clear();
                            } else if let Some(&(pcx, pcy)) = u.path.first() {
                                let px = pcx as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL / 2;
                                let py = pcy as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL / 2;
                                let dx = px - u.x;
                                let dy = py - u.y;
                                let pd = isqrt64(dx * dx + dy * dy);
                                if pd <= def.speed_leptons {
                                    u.x = px;
                                    u.y = py;
                                    u.path.remove(0);
                                } else {
                                    u.x += (dx * def.speed_leptons) / pd;
                                    u.y += (dy * def.speed_leptons) / pd;
                                    u.facing = step_facing(u.facing, vector_to_dir32(dx, dy), 3);
                                }
                            } else {
                                path_requests.push((u.id, rcx, rcy));
                            }
                        } else {
                            u.order = UnitOrder::Idle;
                        }
                    }
                    _ => {}
                }
            }

            // Clamp inside map
            u.x = u.x.clamp(64, map_max_x);
            u.y = u.y.clamp(64, map_max_y);
        }

        // Apply deferred A* requests for harvesters
        for (uid, gx, gy) in path_requests {
            if let Some(u) = self.units.iter().find(|u| u.id == uid) {
                let p = self.find_path(
                    (u.x / LEPTONS_PER_CELL) as i32,
                    (u.y / LEPTONS_PER_CELL) as i32,
                    gx,
                    gy,
                );
                if let Some(um) = self.units.iter_mut().find(|u| u.id == uid) {
                    um.path = p;
                }
            }
        }

        for (idx, amt) in ore_mines {
            let cell = &mut self.grid[idx];
            cell.ore_amount = (cell.ore_amount - amt).max(0);
            if cell.ore_amount == 0 {
                cell.kind = CellKind::Clear;
            }
        }
        for (owner, amt) in ore_deposits {
            self.players[owner as usize].credits += amt;
        }

        // 3. Armed defensive buildings
        for b in &mut self.buildings {
            if b.reload_ticks > 0 {
                b.reload_ticks -= 1;
            }
            if b.hit_flash > 0 {
                b.hit_flash -= 1;
            }
            let Some(def) = self.rules.buildings.get(&b.code) else {
                continue;
            };
            let Some(ref wname) = def.primary_weapon else {
                continue;
            };
            let Some(wdef) = self.rules.weapons.get(wname) else {
                continue;
            };
            if b.reload_ticks > 0 {
                continue;
            }
            let (bx, by) = b.center_leptons();
            let mut best: Option<(u32, i64, i64, i64)> = None;
            for &(eid, ow, ex, ey) in &enemy_units {
                if ow == b.owner {
                    continue;
                }
                let d = isqrt64((ex - bx) * (ex - bx) + (ey - by) * (ey - by));
                if d <= wdef.range_leptons && best.map(|(_, _, _, bd)| d < bd).unwrap_or(true) {
                    best = Some((eid, ex, ey, d));
                }
            }
            if let Some((eid, tx, ty, _)) = best {
                b.reload_ticks = wdef.rof_ticks;
                new_projectiles.push(Projectile {
                    owner: b.owner,
                    x: bx,
                    y: by,
                    tx,
                    ty,
                    speed: 140,
                    weapon: wname.clone(),
                    target_unit: Some(eid),
                    target_building: None,
                    ttl: 25,
                });
            }
        }

        self.projectiles.extend(new_projectiles);

        // 4. Advance projectiles & apply damage
        let mut alive_proj = Vec::with_capacity(self.projectiles.len());
        let mut unit_dmg: Vec<(u32, String)> = Vec::new();
        let mut bldg_dmg: Vec<(u32, String)> = Vec::new();

        for mut p in self.projectiles.drain(..) {
            let dx = p.tx - p.x;
            let dy = p.ty - p.y;
            let d = isqrt64(dx * dx + dy * dy);
            if d <= p.speed || p.ttl == 0 {
                self.explosions.push(ExplosionFx {
                    x: p.tx,
                    y: p.ty,
                    age: 0,
                    max_age: 10,
                    radius_leptons: 130,
                });
                if let Some(uid) = p.target_unit {
                    unit_dmg.push((uid, p.weapon));
                } else if let Some(bid) = p.target_building {
                    bldg_dmg.push((bid, p.weapon));
                }
            } else {
                p.x += (dx * p.speed) / d;
                p.y += (dy * p.speed) / d;
                p.ttl -= 1;
                alive_proj.push(p);
            }
        }
        self.projectiles = alive_proj;

        for (uid, wname) in unit_dmg {
            if let Some(u) = self.units.iter_mut().find(|u| u.id == uid) {
                let armor = self
                    .rules
                    .units
                    .get(&u.code)
                    .map(|d| d.armor)
                    .unwrap_or(ArmorType::Light);
                let dmg = self.rules.compute_damage(&wname, armor);
                u.hp -= dmg;
                u.hit_flash = 3;
            }
        }
        for (bid, wname) in bldg_dmg {
            if let Some(b) = self.buildings.iter_mut().find(|b| b.id == bid) {
                let armor = self
                    .rules
                    .buildings
                    .get(&b.code)
                    .map(|d| d.armor)
                    .unwrap_or(ArmorType::Steel);
                let dmg = self.rules.compute_damage(&wname, armor);
                b.hp -= dmg;
                b.hit_flash = 3;
            }
        }

        // 5. Remove destroyed units & buildings
        let destroyed_bldgs: Vec<(i32, i32, i32)> = self
            .buildings
            .iter()
            .filter(|b| b.hp <= 0)
            .map(|b| (b.cell_x, b.cell_y, b.size))
            .collect();
        if !destroyed_bldgs.is_empty() {
            for (cx, cy, sz) in destroyed_bldgs {
                self.mark_building_footprint(cx, cy, sz, false);
                self.explosions.push(ExplosionFx {
                    x: cx as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL,
                    y: cy as i64 * LEPTONS_PER_CELL + LEPTONS_PER_CELL,
                    age: 0,
                    max_age: 16,
                    radius_leptons: 320,
                });
            }
            self.buildings.retain(|b| b.hp > 0);
            self.recompute_power();
        }
        self.units.retain(|u| u.hp > 0);

        // 6. Age explosion FX
        for fx in &mut self.explosions {
            fx.age += 1;
        }
        self.explosions.retain(|fx| fx.age < fx.max_age);

        // 7. Victory check
        let p0_alive = self.buildings.iter().any(|b| b.owner == 0) || self.units.iter().any(|u| u.owner == 0);
        let p1_alive = self.buildings.iter().any(|b| b.owner == 1) || self.units.iter().any(|u| u.owner == 1);
        if !p1_alive {
            self.winner = Some(0);
        } else if !p0_alive {
            self.winner = Some(1);
        }
    }

    /// Deterministic FNV-1a 64-bit checksum over the entire authoritative game state.
    pub fn state_hash(&self) -> u64 {
        let mut h = Fnv1a::new();
        h.feed_u32(self.tick);
        h.feed_u64(self.rng.state);
        for p in &self.players {
            h.feed_i32(p.credits);
            h.feed_i32(p.power_out);
            h.feed_i32(p.power_in);
        }
        for u in &self.units {
            h.feed_u32(u.id);
            h.feed_i64(u.x);
            h.feed_i64(u.y);
            h.feed_i32(u.hp);
            h.feed_i32(u.facing);
            h.feed_i32(u.turret_facing);
            h.feed_i32(u.ore_cargo);
        }
        for b in &self.buildings {
            h.feed_u32(b.id);
            h.feed_i32(b.hp);
        }
        h.finish()
    }

    pub fn snapshot(&self) -> SimSnapshot {
        let p0 = &self.players[0];
        let inf_pct = p0
            .infantry_queue
            .as_ref()
            .map(|q| (((q.total_ticks - q.ticks_left) * 100) / q.total_ticks.max(1)) as i32)
            .unwrap_or(0);
        let veh_pct = p0
            .vehicle_queue
            .as_ref()
            .map(|q| (((q.total_ticks - q.ticks_left) * 100) / q.total_ticks.max(1)) as i32)
            .unwrap_or(0);

        let units_summary = self
            .units
            .iter()
            .map(|u| {
                let def = self.rules.units.get(&u.code);
                SelectedUnitInfo {
                    id: u.id,
                    code: u.code.clone(),
                    label: def.map(|d| d.label.clone()).unwrap_or_else(|| u.code.clone()),
                    hp: u.hp,
                    max_hp: u.max_hp,
                    owner: u.owner,
                    armor: def.map(|d| format!("{:?}", d.armor)).unwrap_or_default(),
                    weapon: def
                        .and_then(|d| d.primary_weapon.clone())
                        .unwrap_or_else(|| "None".into()),
                    ore_cargo: u.ore_cargo,
                }
            })
            .collect();

        SimSnapshot {
            tick: self.tick,
            state_hash: format!("{:016x}", self.state_hash()),
            rules_loaded: self.rules.loaded_from_ini,
            map_width: self.width,
            map_height: self.height,
            credits: p0.credits,
            power_out: p0.power_out,
            power_in: p0.power_in,
            player_units: self.units.iter().filter(|u| u.owner == 0).count(),
            player_buildings: self.buildings.iter().filter(|b| b.owner == 0).count(),
            ai_units: self.units.iter().filter(|u| u.owner == 1).count(),
            ai_buildings: self.buildings.iter().filter(|b| b.owner == 1).count(),
            ai_credits: self.players[1].credits,
            winner: self.winner,
            infantry_prod: p0.infantry_queue.as_ref().map(|q| q.code.clone()),
            vehicle_prod: p0.vehicle_queue.as_ref().map(|q| q.code.clone()),
            infantry_pct: inf_pct,
            vehicle_pct: veh_pct,
            units_summary,
        }
    }

    /// Renders a crisp RGBA8888 tactical battlefield view directly from authoritative integer state.
    pub fn render_rgba(&self, width: u32, height: u32, selected_ids: &[u32]) -> Vec<u8> {
        let cw = width.clamp(256, 1280) as usize;
        let ch = height.clamp(160, 720) as usize;
        let mut rgba = vec![0u8; cw * ch * 4];

        let cell_w = cw as i64 / self.width as i64;
        let cell_h = ch as i64 / self.height as i64;
        let tile = cell_w.min(cell_h).max(4);
        let off_x = (cw as i64 - tile * self.width as i64) / 2;
        let off_y = (ch as i64 - tile * self.height as i64) / 2;

        // Clear outer frame
        for p in rgba.chunks_exact_mut(4) {
            p[0] = 8;
            p[1] = 12;
            p[2] = 18;
            p[3] = 255;
        }

        let fill_rect = |buf: &mut [u8], x0: i64, y0: i64, w: i64, h: i64, col: [u8; 3]| {
            let sx = x0.max(0) as usize;
            let sy = y0.max(0) as usize;
            let ex = (x0 + w).min(cw as i64).max(0) as usize;
            let ey = (y0 + h).min(ch as i64).max(0) as usize;
            for py in sy..ey {
                let row = py * cw;
                for px in sx..ex {
                    let i = (row + px) * 4;
                    buf[i] = col[0];
                    buf[i + 1] = col[1];
                    buf[i + 2] = col[2];
                    buf[i + 3] = 255;
                }
            }
        };

        let draw_line = |buf: &mut [u8], mut x0: i64, mut y0: i64, x1: i64, y1: i64, col: [u8; 3]| {
            let dx = (x1 - x0).abs();
            let sx = if x0 < x1 { 1 } else { -1 };
            let dy = -(y1 - y0).abs();
            let sy = if y0 < y1 { 1 } else { -1 };
            let mut err = dx + dy;
            for _ in 0..400 {
                if x0 >= 0 && y0 >= 0 && (x0 as usize) < cw && (y0 as usize) < ch {
                    let i = (y0 as usize * cw + x0 as usize) * 4;
                    buf[i] = col[0];
                    buf[i + 1] = col[1];
                    buf[i + 2] = col[2];
                    buf[i + 3] = 255;
                }
                if x0 == x1 && y0 == y1 {
                    break;
                }
                let e2 = 2 * err;
                if e2 >= dy {
                    err += dy;
                    x0 += sx;
                }
                if e2 <= dx {
                    err += dx;
                    y0 += sy;
                }
            }
        };

        // 1. Terrain cells
        for cy in 0..self.height {
            for cx in 0..self.width {
                let cell = self.grid[(cy * self.width + cx) as usize];
                let checker = ((cx + cy) & 1) == 0;
                let col = match cell.kind {
                    CellKind::Clear => {
                        if checker {
                            [42, 58, 38]
                        } else {
                            [38, 53, 35]
                        }
                    }
                    CellKind::Ore => [186, 148, 42],
                    CellKind::Gem => [92, 198, 224],
                    CellKind::Rock => [74, 78, 86],
                    CellKind::Water => [30, 68, 118],
                };
                fill_rect(&mut rgba, off_x + cx as i64 * tile, off_y + cy as i64 * tile, tile, tile, col);
            }
        }

        // 2. Buildings
        for b in &self.buildings {
            let bx = off_x + b.cell_x as i64 * tile;
            let by = off_y + b.cell_y as i64 * tile;
            let bw = b.size as i64 * tile;
            let team = if b.hit_flash > 0 {
                [255, 240, 200]
            } else if b.owner == 0 {
                [56, 126, 224]
            } else {
                [206, 52, 48]
            };
            fill_rect(&mut rgba, bx + 1, by + 1, bw - 2, bw - 2, [34, 40, 48]);
            fill_rect(&mut rgba, bx + 3, by + 3, bw - 6, bw - 6, team);
            if b.code == "REFN" {
                fill_rect(&mut rgba, bx + bw / 3, by + bw / 3, bw / 3, bw / 3, [217, 155, 38]);
            } else if b.code == "POWR" {
                fill_rect(&mut rgba, bx + bw / 3, by + bw / 3, bw / 3, bw / 3, [63, 185, 80]);
            }
            // Health bar
            let hp_w = ((bw - 4) * b.hp.max(0) as i64) / b.max_hp.max(1) as i64;
            fill_rect(&mut rgba, bx + 2, by - 3, bw - 4, 2, [20, 20, 20]);
            let hp_col = if b.hp * 2 > b.max_hp {
                [63, 185, 80]
            } else {
                [220, 72, 54]
            };
            fill_rect(&mut rgba, bx + 2, by - 3, hp_w, 2, hp_col);
        }

        // 3. Units
        for u in &self.units {
            let ux = off_x + (u.x * tile) / LEPTONS_PER_CELL;
            let uy = off_y + (u.y * tile) / LEPTONS_PER_CELL;
            let is_sel = selected_ids.contains(&u.id);
            let is_inf = self.rules.units.get(&u.code).map(|d| d.is_infantry).unwrap_or(false);
            let rad = if is_inf { (tile / 4).max(2) } else { (tile / 2).max(4) };

            if is_sel {
                fill_rect(&mut rgba, ux - rad - 2, uy - rad - 2, (rad + 2) * 2, (rad + 2) * 2, [217, 155, 38]);
            }
            let body_col = if u.hit_flash > 0 {
                [255, 244, 210]
            } else if u.code == "CMIN" || u.code == "HARV" {
                [230, 178, 44]
            } else if u.owner == 0 {
                [72, 152, 250]
            } else {
                [224, 62, 56]
            };
            fill_rect(&mut rgba, ux - rad, uy - rad, rad * 2, rad * 2, body_col);

            // Turret barrel vector
            let (vx, vy) = DIR32_VEC[(u.turret_facing & 31) as usize];
            draw_line(
                &mut rgba,
                ux,
                uy,
                ux + (vx * (rad + 4)) / 100,
                uy + (vy * (rad + 4)) / 100,
                [240, 244, 248],
            );

            // Tiny HP bar
            let bar_w = (rad * 2).max(6);
            let hp_w = (bar_w * u.hp.max(0) as i64) / u.max_hp.max(1) as i64;
            fill_rect(&mut rgba, ux - bar_w / 2, uy - rad - 5, bar_w, 2, [18, 20, 24]);
            fill_rect(&mut rgba, ux - bar_w / 2, uy - rad - 5, hp_w, 2, [63, 185, 80]);
        }

        // 4. Projectiles & Explosions
        for p in &self.projectiles {
            let px = off_x + (p.x * tile) / LEPTONS_PER_CELL;
            let py = off_y + (p.y * tile) / LEPTONS_PER_CELL;
            fill_rect(&mut rgba, px - 1, py - 1, 3, 3, [255, 232, 110]);
        }
        for fx in &self.explosions {
            let ex = off_x + (fx.x * tile) / LEPTONS_PER_CELL;
            let ey = off_y + (fx.y * tile) / LEPTONS_PER_CELL;
            let r = ((fx.radius_leptons * tile * (fx.age as i64 + 1)) / (LEPTONS_PER_CELL * fx.max_age.max(1) as i64)).max(2);
            let col = if fx.age * 2 < fx.max_age {
                [255, 198, 64]
            } else {
                [214, 72, 34]
            };
            fill_rect(&mut rgba, ex - r, ey - r, r * 2, r * 2, col);
        }

        rgba
    }

    /// Renders a compact crisp radar minimap for the classic RA2 sidebar.
    pub fn render_minimap_rgba(&self, width: u32, height: u32, selected_ids: &[u32]) -> Vec<u8> {
        let cw = width.clamp(64, 256) as usize;
        let ch = height.clamp(64, 256) as usize;
        let mut rgba = vec![0u8; cw * ch * 4];

        for py in 0..ch {
            let cy = ((py * self.height as usize) / ch).min((self.height - 1) as usize) as i32;
            for px in 0..cw {
                let cx = ((px * self.width as usize) / cw).min((self.width - 1) as usize) as i32;
                let cell = self.grid[(cy * self.width + cx) as usize];
                let col = match cell.kind {
                    CellKind::Clear => [22, 34, 26],
                    CellKind::Ore => [186, 148, 42],
                    CellKind::Gem => [82, 192, 224],
                    CellKind::Rock => [82, 86, 94],
                    CellKind::Water => [26, 60, 108],
                };
                let i = (py * cw + px) * 4;
                rgba[i] = col[0];
                rgba[i + 1] = col[1];
                rgba[i + 2] = col[2];
                rgba[i + 3] = 255;
            }
        }

        let plot_dot = |buf: &mut [u8], x: usize, y: usize, rad: isize, col: [u8; 3]| {
            for dy in -rad..=rad {
                let py = y as isize + dy;
                if py < 0 || py >= ch as isize {
                    continue;
                }
                for dx in -rad..=rad {
                    let px = x as isize + dx;
                    if px < 0 || px >= cw as isize {
                        continue;
                    }
                    let i = (py as usize * cw + px as usize) * 4;
                    buf[i] = col[0];
                    buf[i + 1] = col[1];
                    buf[i + 2] = col[2];
                    buf[i + 3] = 255;
                }
            }
        };

        for b in &self.buildings {
            let px = ((b.cell_x as usize + 1) * cw) / self.width.max(1) as usize;
            let py = ((b.cell_y as usize + 1) * ch) / self.height.max(1) as usize;
            let col = if b.owner == 0 { [68, 148, 250] } else { [224, 58, 52] };
            plot_dot(&mut rgba, px, py, 2, col);
        }

        for u in &self.units {
            let px = ((u.x * cw as i64) / (self.width as i64 * LEPTONS_PER_CELL)).clamp(0, cw as i64 - 1) as usize;
            let py = ((u.y * ch as i64) / (self.height as i64 * LEPTONS_PER_CELL)).clamp(0, ch as i64 - 1) as usize;
            let col = if selected_ids.contains(&u.id) {
                [255, 224, 96]
            } else if u.code == "CMIN" || u.code == "HARV" {
                [230, 178, 44]
            } else if u.owner == 0 {
                [128, 198, 255]
            } else {
                [255, 96, 88]
            };
            plot_dot(&mut rgba, px, py, 1, col);
        }

        // Crisp tactical radar border
        for x in 0..cw {
            for y in [0usize, ch - 1] {
                let i = (y * cw + x) * 4;
                rgba[i] = 68;
                rgba[i + 1] = 88;
                rgba[i + 2] = 108;
                rgba[i + 3] = 255;
            }
        }
        for y in 0..ch {
            for x in [0usize, cw - 1] {
                let i = (y * cw + x) * 4;
                rgba[i] = 68;
                rgba[i + 1] = 88;
                rgba[i + 2] = 108;
                rgba[i + 3] = 255;
            }
        }

        rgba
    }

    /// Loads real terrain/waypoints/obstacles from a `.map` inside `multi.mix` into a playable 40x24 grid.
    pub fn from_real_map(rules: RulesDb, asset_dir: &str, map_name: &str, seed: u64) -> Self {
        let root = Path::new(asset_dir);
        let Some(multi_path) = find_file_ci(root, "multi.mix") else {
            return Self::new_skirmish(rules, 40, 24, seed);
        };
        let Ok((mut multi_file, multi_mix)) = MixArchive::open_file(&multi_path) else {
            return Self::new_skirmish(rules, 40, 24, seed);
        };
        let Some(entry) = multi_mix.find_by_name(map_name) else {
            return Self::new_skirmish(rules, 40, 24, seed);
        };
        let Ok(raw_map) = multi_mix.read_entry_bytes(&mut multi_file, 0, entry) else {
            return Self::new_skirmish(rules, 40, 24, seed);
        };

        let sections = parse_ini_sections(&raw_map);
        let Some(iso_lines) = sections.get("IsoMapPack5") else {
            return Self::new_skirmish(rules, 40, 24, seed);
        };
        let mut b64 = String::with_capacity(iso_lines.len() * 64);
        for line in iso_lines {
            if let Some((_, val)) = line.split_once('=') {
                b64.push_str(val.trim());
            }
        }
        let Ok(packed) = BASE64.decode(b64.as_bytes()) else {
            return Self::new_skirmish(rules, 40, 24, seed);
        };
        let Ok(iso_raw) = decompress_format5_chunks(&packed) else {
            return Self::new_skirmish(rules, 40, 24, seed);
        };

        let count = iso_raw.len() / 11;
        if count == 0 {
            return Self::new_skirmish(rules, 40, 24, seed);
        }

        let mut min_rx = i32::MAX;
        let mut max_rx = i32::MIN;
        let mut min_ry = i32::MAX;
        let mut max_ry = i32::MIN;
        for i in 0..count {
            let off = i * 11;
            let rx = i16::from_le_bytes([iso_raw[off], iso_raw[off + 1]]) as i32;
            let ry = i16::from_le_bytes([iso_raw[off + 2], iso_raw[off + 3]]) as i32;
            min_rx = min_rx.min(rx);
            max_rx = max_rx.max(rx);
            min_ry = min_ry.min(ry);
            max_ry = max_ry.max(ry);
        }

        let span_x = (max_rx - min_rx).max(1);
        let span_y = (max_ry - min_ry).max(1);
        let w = 40i32;
        let h = 24i32;

        // Parse real [Waypoints] 0 & 1
        let mut wp0 = (5i32, 6i32);
        let mut wp1 = (w - 8, h - 8);
        if let Some(wps) = sections.get("Waypoints") {
            for ln in wps {
                if let Some((k, v)) = ln.split_once('=') {
                    if let (Ok(id), Ok(packed_c)) = (k.trim().parse::<i32>(), v.trim().parse::<i32>()) {
                        let rx = packed_c % 1000;
                        let ry = packed_c / 1000;
                        let nx = (((rx - min_rx) * (w - 10)) / span_x + 4).clamp(4, w - 9);
                        let ny = (((ry - min_ry) * (h - 10)) / span_y + 4).clamp(4, h - 9);
                        if id == 0 {
                            wp0 = (nx, ny);
                        } else if id == 1 {
                            wp1 = (nx, ny);
                        }
                    }
                }
            }
        }

        let mut grid = vec![
            GridCell {
                kind: CellKind::Clear,
                ore_amount: 0,
                blocked_by_building: false,
            };
            (w * h) as usize
        ];

        // Project real [Terrain] trees/rocks sparsely as natural tactical cover
        if let Some(tlines) = sections.get("Terrain") {
            for (idx, ln) in tlines.iter().enumerate() {
                if idx % 3 != 0 {
                    continue;
                }
                if let Some((k, _)) = ln.split_once('=') {
                    if let Ok(packed_c) = k.trim().parse::<i32>() {
                        let rx = packed_c % 1000;
                        let ry = packed_c / 1000;
                        let nx = (((rx - min_rx) * (w - 1)) / span_x).clamp(0, w - 1);
                        let ny = (((ry - min_ry) * (h - 1)) / span_y).clamp(0, h - 1);
                        let near_wp0 = (nx - wp0.0).abs() <= 5 && (ny - wp0.1).abs() <= 5;
                        let near_wp1 = (nx - wp1.0).abs() <= 5 && (ny - wp1.1).abs() <= 5;
                        if !near_wp0 && !near_wp1 {
                            grid[(ny * w + nx) as usize].kind = CellKind::Rock;
                        }
                    }
                }
            }
        }

        // Place rich ore near each real waypoint + gems at map center
        let mut paint_ore = |cx: i32, cy: i32, kind: CellKind, amt: i32| {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let tx = (cx + dx).clamp(1, w - 2);
                    let ty = (cy + dy).clamp(1, h - 2);
                    let cell = &mut grid[(ty * w + tx) as usize];
                    if cell.kind == CellKind::Clear {
                        cell.kind = kind;
                        cell.ore_amount = amt;
                    }
                }
            }
        };
        paint_ore((wp0.0 + 4).clamp(2, w - 3), (wp0.1 + 5).clamp(2, h - 3), CellKind::Ore, 900);
        paint_ore((wp1.0 - 4).clamp(2, w - 3), (wp1.1 - 5).clamp(2, h - 3), CellKind::Ore, 900);
        paint_ore(w / 2, h / 2, CellKind::Gem, 1500);

        let mut sim = Self {
            rules,
            width: w,
            height: h,
            tick: 0,
            grid,
            units: Vec::new(),
            buildings: Vec::new(),
            projectiles: Vec::new(),
            explosions: Vec::new(),
            players: [
                PlayerState {
                    credits: 7000,
                    power_out: 0,
                    power_in: 0,
                    infantry_queue: None,
                    vehicle_queue: None,
                    ai_timer: 0,
                    ai_wave: 0,
                },
                PlayerState {
                    credits: 7000,
                    power_out: 0,
                    power_in: 0,
                    infantry_queue: None,
                    vehicle_queue: None,
                    ai_timer: 50,
                    ai_wave: 0,
                },
            ],
            next_id: 1,
            winner: None,
            rng: SplitMix64::new(seed),
        };

        // Player base at WP0
        let (p0x, p0y) = (wp0.0.clamp(2, w - 10), wp0.1.clamp(2, h - 8));
        sim.spawn_building(0, "CNST", p0x, p0y);
        sim.spawn_building(0, "POWR", p0x + 3, p0y);
        sim.spawn_building(0, "REFN", p0x, p0y + 3);
        sim.spawn_building(0, "BRKS", p0x + 3, p0y + 3);
        sim.spawn_building(0, "WEAP", p0x + 6, p0y + 1);
        sim.spawn_unit(0, "CMIN", p0x + 2, p0y + 5);
        sim.spawn_unit(0, "MTNK", p0x + 8, p0y + 2);
        sim.spawn_unit(0, "MTNK", p0x + 8, p0y + 4);
        sim.spawn_unit(0, "E1", p0x + 6, p0y + 5);
        sim.spawn_unit(0, "E1", p0x + 7, p0y + 5);

        // AI base at WP1
        let (p1x, p1y) = (wp1.0.clamp(2, w - 10), wp1.1.clamp(2, h - 8));
        sim.spawn_building(1, "CNST", p1x, p1y);
        sim.spawn_building(1, "POWR", p1x + 3, p1y);
        sim.spawn_building(1, "REFN", p1x, p1y + 3);
        sim.spawn_building(1, "BRKS", p1x + 3, p1y + 3);
        sim.spawn_building(1, "WEAP", p1x + 6, p1y + 1);
        sim.spawn_unit(1, "HARV", (p1x - 1).max(1), (p1y + 2).min(h - 2));
        sim.spawn_unit(1, "HTNK", (p1x - 1).max(1), p1y);
        sim.spawn_unit(1, "HTNK", (p1x - 1).max(1), (p1y + 1).min(h - 2));
        sim.spawn_unit(1, "E2", p1x + 1, (p1y - 1).max(1));
        sim.spawn_unit(1, "E2", p1x + 2, (p1y - 1).max(1));

        sim.recompute_power();
        sim
    }
}

// ---------------------------------------------------------------------------
// JNI-safe global handle helpers
// ---------------------------------------------------------------------------

pub fn global_start(asset_dir: &str, width: i32, height: i32, seed: u64) -> String {
    let rules = RulesDb::load_from_asset_dir(asset_dir);
    let sim = Simulation::new_skirmish(rules, width, height, seed);
    let json = serde_json::to_string(&sim.snapshot()).unwrap_or_else(|e| format!(r#"{{"error":"{e}"}}"#));
    if let Ok(mut guard) = GLOBAL_SIM.lock() {
        *guard = Some(sim);
    }
    json
}

pub fn global_start_on_map(asset_dir: &str, map_name: &str, seed: u64) -> String {
    let rules = RulesDb::load_from_asset_dir(asset_dir);
    let sim = Simulation::from_real_map(rules, asset_dir, map_name, seed);
    let json = serde_json::to_string(&sim.snapshot()).unwrap_or_else(|e| format!(r#"{{"error":"{e}"}}"#));
    if let Ok(mut guard) = GLOBAL_SIM.lock() {
        *guard = Some(sim);
    }
    json
}

pub fn global_step(ticks: i32) -> String {
    let safe_ticks = ticks.clamp(0, 10) as usize;
    if let Ok(mut guard) = GLOBAL_SIM.lock() {
        if let Some(sim) = guard.as_mut() {
            for _ in 0..safe_ticks {
                sim.step();
            }
            return serde_json::to_string(&sim.snapshot())
                .unwrap_or_else(|e| format!(r#"{{"error":"{e}"}}"#));
        }
    }
    r#"{"error":"Simulation not started"}"#.to_string()
}

pub fn global_command(cmd_json: &str) -> bool {
    let Ok(cmd) = serde_json::from_str::<SimCommand>(cmd_json) else {
        return false;
    };
    if let Ok(mut guard) = GLOBAL_SIM.lock() {
        if let Some(sim) = guard.as_mut() {
            return sim.apply_command(0, cmd);
        }
    }
    false
}

pub fn global_render(width: u32, height: u32, selected_csv: &str) -> Option<(u32, u32, Vec<u8>)> {
    let sel: Vec<u32> = selected_csv
        .split(',')
        .filter_map(|s| s.trim().parse::<u32>().ok())
        .collect();
    if let Ok(guard) = GLOBAL_SIM.lock() {
        if let Some(sim) = guard.as_ref() {
            let cw = width.clamp(256, 1280);
            let ch = height.clamp(160, 720);
            return Some((cw, ch, sim.render_rgba(cw, ch, &sel)));
        }
    }
    None
}

pub fn global_render_minimap(width: u32, height: u32, selected_csv: &str) -> Option<(u32, u32, Vec<u8>)> {
    let sel: Vec<u32> = selected_csv
        .split(',')
        .filter_map(|s| s.trim().parse::<u32>().ok())
        .collect();
    if let Ok(guard) = GLOBAL_SIM.lock() {
        if let Some(sim) = guard.as_ref() {
            let cw = width.clamp(64, 256);
            let ch = height.clamp(64, 256);
            return Some((cw, ch, sim.render_minimap_rgba(cw, ch, &sel)));
        }
    }
    None
}

pub fn global_stop() {
    if let Ok(mut guard) = GLOBAL_SIM.lock() {
        *guard = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_determinism_identical_hash() {
        let mut a = Simulation::new_skirmish(RulesDb::defaults(), 36, 22, 0xDEAD_BEEF_1234);
        let mut b = Simulation::new_skirmish(RulesDb::defaults(), 36, 22, 0xDEAD_BEEF_1234);

        let cmd = SimCommand::AttackMove {
            unit_ids: vec![7, 8],
            cell_x: 24,
            cell_y: 12,
        };
        a.apply_command(0, cmd.clone());
        b.apply_command(0, cmd);

        for _ in 0..180 {
            a.step();
            b.step();
        }
        assert_eq!(a.state_hash(), b.state_hash());
    }

    #[test]
    fn test_rules_ini_override_and_warhead_scaling() {
        let sample_ini = b"
[MTNK]
Cost=750
Strength=320
Speed=7
Armor=heavy
Primary=105mm

[105mm]
Damage=70
ROF=50
Range=5.75
Warhead=AP

[AP]
Verses=30%,30%,30%,75%,100%,100%,60%,75%,50%,100%,100%
";
        let db = RulesDb::from_rules_ini(sample_ini);
        let mtnk = db.units.get("MTNK").expect("mtnk");
        assert_eq!(mtnk.cost, 750);
        assert_eq!(mtnk.max_hp, 320);
        assert_eq!(db.compute_damage("105mm", ArmorType::Heavy), 70);
        assert_eq!(db.compute_damage("105mm", ArmorType::None), 21);
    }

    #[test]
    fn test_astar_avoids_rock_ridge() {
        let sim = Simulation::new_skirmish(RulesDb::defaults(), 36, 22, 42);
        let path = sim.find_path(14, 14, 22, 14);
        assert!(!path.is_empty());
        for (cx, cy) in &path {
            assert!(sim.is_passable(*cx, *cy), "Path stepped on blocked cell ({cx},{cy})");
        }
    }

    #[test]
    fn test_harvester_mines_and_deposits_credits() {
        let mut sim = Simulation::new_skirmish(RulesDb::defaults(), 32, 20, 99);
        let start_credits = sim.players[0].credits;
        for _ in 0..320 {
            sim.step();
        }
        assert!(
            sim.players[0].credits > start_credits,
            "Expected harvester to deposit credits (> {start_credits}), got {}",
            sim.players[0].credits
        );
    }
}
