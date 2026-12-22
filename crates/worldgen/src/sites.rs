//! Cell-accurate dark-fantasy Sites: from ancient weathered Númenórean /
//! classical stone ruins (colonnades, broken arches, fallen column drums,
//! watch-keeps, sunken pillared temples) to vast, brooding, asymmetrical
//! mega-dungeons like the ~1,840×820 sprawling Haunted Manor and the looming
//! Undertower spire.
//!
//! Each `Site` is compiled once during `WorldPlan` construction into a compact
//! 2-byte-per-cell (`fg`, `bg`) canvas using organic architectural primitives,
//! soft edge erosion, natural earth/cave intrusion, scarce gothic lighting,
//! and looping Elden-Ring-style shortcuts.

mod interiors;

use std::collections::HashMap;

use platypus_sim::CHUNK;
use platypus_sim::rng::{Rng, hash};

use crate::{HangingKind, Spawn};
use crate::biome::Biome;
use crate::plan::{Band, Scale};

/// Compact material vocabulary for site blueprints (1 byte each).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteMat {
    /// Leave natural terrain, caves, or trees untouched.
    Keep = 0,
    Air,
    /// Natural raw rock (for organic blending & cave intrusions).
    Stone,
    Sandstone,
    /// Pale ancient Númenórean / classical dressed monolith stone (large worn slabs).
    CarvedStone,
    /// Dark mossy gothic sculpted stone (3D-shaded statues, arches, gravestones).
    SculptedStone,
    /// Classical fluted column stone (vertical Greek/Númenórean fluting grooves).
    FlutedColumn,
    Ashlar,
    CryptStone,
    Cobblestone,
    StoneWall,
    Brick,
    CrackedStone,
    CrackedAshlar,
    FalseWall,
    FalseAshlar,
    Slate,
    Basalt,
    Obsidian,
    Planks,
    WoodWall,
    Timber,
    RoofTiles,
    Plaster,
    Platform,
    Door,
    LeadedGlass,
    StainedGlass,
    RoseGlass,
    Glass,
    Crystal,
    Water,
    Oil,
    Spikes,
    Gravel,
    Dirt,
    Grass,
    Moss,
    Cobweb,
    GlowVine,
    TallGrass,
    Charcoal,
    DuskPlaster,
    KeepWall,
    FlutedWall,
    OakPanel,
    MoonGlass,
    DiamondPane,
}

impl SiteMat {
    /// Solid structural or terrain material (blocks movement / holds weight).
    pub fn is_solid(self) -> bool {
        matches!(
            self,
            Self::Stone
                | Self::Sandstone
                | Self::CarvedStone
                | Self::SculptedStone
                | Self::FlutedColumn
                | Self::Ashlar
                | Self::CryptStone
                | Self::Cobblestone
                | Self::Brick
                | Self::CrackedStone
                | Self::CrackedAshlar
                | Self::Slate
                | Self::Basalt
                | Self::Obsidian
                | Self::Planks
                | Self::Timber
                | Self::RoofTiles
                | Self::Door
                | Self::Glass
                | Self::Crystal
                | Self::Gravel
                | Self::Dirt
                | Self::Grass
        )
    }

    /// Ancient / structural stonework eligible for organic edge softening.
    fn is_masonry(self) -> bool {
        matches!(
            self,
            Self::Stone
                | Self::Sandstone
                | Self::CarvedStone
                | Self::SculptedStone
                | Self::FlutedColumn
                | Self::Ashlar
                | Self::CryptStone
                | Self::Cobblestone
                | Self::Brick
                | Self::Slate
                | Self::Basalt
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteKind {
    Sanctuary,
    Undertower,
    HauntedMansion,
    RuinedCitadel,
    AncientColonnade,
    FallenMonolith,
    Watchtower,
    BrokenBridge,
    SunkenColonnade,
}

impl SiteKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Sanctuary => "sanctuary",
            Self::Undertower => "undertower",
            Self::HauntedMansion => "haunted_mansion",
            Self::RuinedCitadel => "ruined_citadel",
            Self::AncientColonnade => "ancient_colonnade",
            Self::FallenMonolith => "fallen_monolith",
            Self::Watchtower => "watchtower",
            Self::BrokenBridge => "broken_bridge",
            Self::SunkenColonnade => "sunken_colonnade",
        }
    }

    pub fn is_landmark(self) -> bool {
        matches!(self, Self::Sanctuary | Self::Undertower | Self::HauntedMansion | Self::RuinedCitadel | Self::SunkenColonnade | Self::AncientColonnade | Self::Watchtower)
    }
}

/// Interactive / narrative hooks placed directly in site blueprints for future
/// scroll, dialogue, shrine, and puzzle systems.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteMarkerKind {
    Lore(&'static str),
    Shrine,
    SealedGate,
    Puzzle(&'static str),
}

/// A compiled site placed in world coordinates `(x0, y0) .. (x0 + w, y0 + h)`.
#[derive(Clone, Debug)]
pub struct Site {
    pub kind: SiteKind,
    pub x0: i32,
    pub y0: i32,
    pub w: i32,
    pub h: i32,
    pub anchor: (i32, i32),
    /// Row-major (`ly * w + lx`), `y` increasing upward.
    fg: Vec<SiteMat>,
    bg: Vec<SiteMat>,
    pub spawns: Vec<(i32, i32, Spawn)>,
    pub markers: Vec<(i32, i32, SiteMarkerKind)>,
    pub chip: f32,
    pub grime: f32,
}

impl Site {
    pub fn bbox(&self) -> (i32, i32, i32, i32) {
        (self.x0, self.y0, self.x0 + self.w, self.y0 + self.h)
    }

    #[inline]
    pub fn cell_at(&self, x: i32, y: i32) -> Option<(SiteMat, SiteMat)> {
        if x < self.x0 || x >= self.x0 + self.w || y < self.y0 || y >= self.y0 + self.h {
            return None;
        }
        let idx = ((y - self.y0) * self.w + (x - self.x0)) as usize;
        let (fg, bg) = (self.fg[idx], self.bg[idx]);
        if fg == SiteMat::Keep && bg == SiteMat::Keep {
            None
        } else {
            Some((fg, bg))
        }
    }

    pub fn checksum(&self) -> u64 {
        let mut h = hash(&[0x517E, self.kind as u64, self.x0 as u64, self.y0 as u64, self.w as u64, self.h as u64]);
        h = hash(&[h, self.spawns.len() as u64, self.markers.len() as u64]);
        h
    }
}

/// All planned sites in a world, indexed by chunk for O(1) per-chunk queries.
#[derive(Clone, Debug, Default)]
pub struct Sites {
    pub list: Vec<Site>,
    by_chunk: HashMap<(i32, i32), Vec<u16>>,
}

impl Sites {
    pub fn new(list: Vec<Site>) -> Self {
        let mut by_chunk: HashMap<(i32, i32), Vec<u16>> = HashMap::new();
        for (i, s) in list.iter().enumerate() {
            let (x0, y0, x1, y1) = s.bbox();
            let cx0 = x0.div_euclid(CHUNK);
            let cx1 = (x1 - 1).div_euclid(CHUNK);
            let cy0 = y0.div_euclid(CHUNK);
            let cy1 = (y1 - 1).div_euclid(CHUNK);
            for cy in cy0..=cy1 {
                for cx in cx0..=cx1 {
                    by_chunk.entry((cx, cy)).or_default().push(i as u16);
                }
            }
        }
        Self { list, by_chunk }
    }

    #[inline]
    pub fn has_in_chunk(&self, cx: i32, cy: i32) -> bool {
        self.by_chunk.contains_key(&(cx, cy))
    }

    pub fn in_chunk(&self, cx: i32, cy: i32) -> impl Iterator<Item = &Site> {
        let slice = self.by_chunk.get(&(cx, cy)).map(Vec::as_slice).unwrap_or(&[]);
        slice.iter().map(|&i| &self.list[i as usize])
    }

    #[inline]
    pub fn cell_at(&self, x: i32, y: i32) -> Option<(SiteMat, SiteMat, &Site)> {
        let slice = self.by_chunk.get(&(x.div_euclid(CHUNK), y.div_euclid(CHUNK)))?;
        for &i in slice.iter().rev() {
            let s = &self.list[i as usize];
            if let Some((fg, bg)) = s.cell_at(x, y) {
                return Some((fg, bg, s));
            }
        }
        None
    }

    pub fn near_column(&self, x: i32, margin: i32) -> bool {
        self.list.iter().any(|s| x >= s.x0 - margin && x < s.x0 + s.w + margin)
    }

    /// True if `(x, y)` lies inside the footprint of any generated site
    /// (Haunted Manor, courtyard, crypt, deep mine, ruins, etc.).
    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.list
            .iter()
            .any(|s| x >= s.x0 - 16 && x < s.x0 + s.w + 16 && y >= s.y0 - 16 && y < s.y0 + s.h + 16)
    }

    pub fn surface_blocks(&self, x: i32, margin: i32) -> bool {
        self.list.iter().filter(|s| s.kind != SiteKind::SunkenColonnade).any(|s| x >= s.x0 - margin && x < s.x0 + s.w + margin)
    }

    pub fn sanctuary_bounds(&self) -> Option<(i32, i32, i32, i32)> {
        self.list.iter().find(|s| s.kind == SiteKind::Sanctuary).map(Site::bbox)
    }

    pub fn checksum(&self) -> u64 {
        let mut h = 0x517E_0002u64;
        for s in &self.list {
            h = hash(&[h, s.checksum()]);
        }
        h
    }
}

// ---------------------------------------------------------------------------
// Organic Architectural Canvas & Weathering Engine
// ---------------------------------------------------------------------------

struct Canvas {
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    fg: Vec<SiteMat>,
    bg: Vec<SiteMat>,
    spawns: Vec<(i32, i32, Spawn)>,
    markers: Vec<(i32, i32, SiteMarkerKind)>,
}

impl Canvas {
    fn new(x0: i32, y0: i32, w: i32, h: i32) -> Self {
        let n = (w * h) as usize;
        Self { x0, y0, w, h, fg: vec![SiteMat::Keep; n], bg: vec![SiteMat::Keep; n], spawns: Vec::new(), markers: Vec::new() }
    }

    #[inline]
    fn idx(&self, lx: i32, ly: i32) -> Option<usize> {
        if lx >= 0 && lx < self.w && ly >= 0 && ly < self.h { Some((ly * self.w + lx) as usize) } else { None }
    }

    #[inline]
    fn get_fg(&self, lx: i32, ly: i32) -> SiteMat {
        self.idx(lx, ly).map_or(SiteMat::Keep, |i| self.fg[i])
    }

    #[inline]
    fn get_bg(&self, lx: i32, ly: i32) -> SiteMat {
        self.idx(lx, ly).map_or(SiteMat::Keep, |i| self.bg[i])
    }

    #[inline]
    fn set(&mut self, lx: i32, ly: i32, fg: SiteMat, bg: SiteMat) {
        if let Some(i) = self.idx(lx, ly) {
            self.fg[i] = fg;
            self.bg[i] = bg;
        }
    }

    #[inline]
    fn set_fg(&mut self, lx: i32, ly: i32, fg: SiteMat) {
        if let Some(i) = self.idx(lx, ly) {
            self.fg[i] = fg;
        }
    }

    #[inline]
    fn set_bg(&mut self, lx: i32, ly: i32, bg: SiteMat) {
        if let Some(i) = self.idx(lx, ly) {
            self.bg[i] = bg;
        }
    }

    fn spawn(&mut self, lx: i32, ly: i32, what: Spawn) {
        self.spawns.push((self.x0 + lx, self.y0 + ly, what));
    }

    fn marker(&mut self, lx: i32, ly: i32, what: SiteMarkerKind) {
        self.markers.push((self.x0 + lx, self.y0 + ly, what));
    }

    fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, fg: SiteMat, bg: SiteMat) {
        for y in y0..y1 {
            for x in x0..x1 {
                self.set(x, y, fg, bg);
            }
        }
    }

    fn rect_fg(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, fg: SiteMat) {
        for y in y0..y1 {
            for x in x0..x1 {
                self.set_fg(x, y, fg);
            }
        }
    }

    fn rect_bg(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, bg: SiteMat) {
        for y in y0..y1 {
            for x in x0..x1 {
                self.set_bg(x, y, bg);
            }
        }
    }

    /// Stepped, terrain-hugging stone foundation under `x0..x1` from `y_floor`
    /// down into natural ground, plus sloped earthen talus at both flanks so
    /// ruins feel sunk into centuries of soil.
    fn foundation(&mut self, x0: i32, x1: i32, y_floor: i32, stone: SiteMat, surface: &dyn Fn(i32) -> i32) {
        for lx in x0..x1 {
            let wx = self.x0 + lx;
            let ground_ly = (surface(wx) - self.y0).clamp(2, y_floor);
            let sink = (ground_ly - 18).max(0);
            for ly in sink..y_floor {
                let m = if ly < ground_ly - 5 && ((lx * 5 + ly * 7) % 5 == 0) {
                    SiteMat::Stone
                } else if ((lx * 3 + ly * 11) % 9) == 0 {
                    SiteMat::Cobblestone
                } else {
                    stone
                };
                self.set(lx, ly, m, stone);
            }
        }
        // Sloped earthen banking lapping up against the exterior plinth.
        for side in [-1i32, 1] {
            let edge = if side < 0 { x0 } else { x1 - 1 };
            for step in 1..=32 {
                let lx = edge + side * step;
                let wx = self.x0 + lx;
                let ground_ly = surface(wx) - self.y0;
                let bank = y_floor - (step * 3 / 5);
                if bank > ground_ly {
                    for ly in ground_ly.max(0)..bank.min(self.h) {
                        let m = if ly >= bank - 2 { SiteMat::Grass } else { SiteMat::Dirt };
                        if self.get_fg(lx, ly) == SiteMat::Keep {
                            self.set_fg(lx, ly, m);
                        }
                    }
                }
            }
        }
    }

    /// Pointed gothic arch height at horizontal offset `dx` from center.
    fn arch_y(dx: i32, half_w: i32, spring_h: i32, apex_h: i32) -> Option<i32> {
        let ax = dx.abs();
        if ax > half_w {
            return None;
        }
        let span = (apex_h - spring_h).max(1) as f32;
        let t = ax as f32 / half_w.max(1) as f32;
        let curve = (1.0 - t).powf(0.68);
        Some(spring_h + (span * curve).round() as i32)
    }

    /// Round Roman / Númenórean semicircular arch height at offset `dx`.
    fn round_arch_y(dx: i32, half_w: i32, spring_h: i32) -> Option<i32> {
        let ax = dx.abs();
        if ax > half_w {
            return None;
        }
        let r = half_w.max(1) as f32;
        let dy = (r * r - (ax as f32) * (ax as f32)).max(0.0).sqrt();
        Some(spring_h + dy.round() as i32)
    }

    fn pointed_arch_cut(&mut self, cx: i32, y_base: i32, half_w: i32, spring_h: i32, apex_h: i32, bg_fill: SiteMat) {
        for dx in -half_w..=half_w {
            if let Some(top) = Self::arch_y(dx, half_w, spring_h, apex_h) {
                for dy in 0..top {
                    self.set(cx + dx, y_base + dy, SiteMat::Air, bg_fill);
                }
            }
        }
    }

    fn round_arch_cut(&mut self, cx: i32, y_base: i32, half_w: i32, spring_h: i32, bg_fill: SiteMat) {
        for dx in -half_w..=half_w {
            if let Some(top) = Self::round_arch_y(dx, half_w, spring_h) {
                for dy in 0..top {
                    self.set(cx + dx, y_base + dy, SiteMat::Air, bg_fill);
                }
            }
        }
    }

    fn pointed_arch_frame(&mut self, cx: i32, y_base: i32, half_w: i32, spring_h: i32, apex_h: i32, thick: i32, frame: SiteMat, bg_fill: SiteMat) {
        let ohw = half_w + thick;
        for dx in -ohw..=ohw {
            if let Some(outer_top) = Self::arch_y(dx, ohw, spring_h, apex_h + thick) {
                let inner_top = Self::arch_y(dx, half_w, spring_h, apex_h).unwrap_or(0);
                for dy in 0..outer_top {
                    if dx.abs() < half_w && dy < inner_top {
                        self.set(cx + dx, y_base + dy, SiteMat::Air, bg_fill);
                    } else {
                        self.set(cx + dx, y_base + dy, frame, frame);
                    }
                }
            }
        }
    }

    /// Ancient Greek / Númenórean fluted stone column with stepped plinth,
    /// subtly tapered fluted shaft (`FlutedColumn`), and carved Doric capital
    /// — or jaggedly snapped mid-shaft when `broken_at < h`.
    /// When `bg_only` is true, draws purely in the background layer so it adds
    /// monumental depth without obstructing combat or movement!
    fn classical_column(&mut self, cx: i32, y_base: i32, full_h: i32, half_w: i32, broken_h: Option<i32>, bg_only: bool, seed: u64) {
        let h = broken_h.unwrap_or(full_h);
        let intact = broken_h.is_none();
        let put = |c: &mut Self, lx: i32, ly: i32, mat: SiteMat| {
            if bg_only {
                c.set_bg(lx, ly, mat);
            } else {
                c.set(lx, ly, mat, mat);
            }
        };
        // Stepped stylobate & torus base.
        for dy in 0..5 {
            let bw = half_w + 5 - dy / 2;
            for dx in -bw..=bw {
                put(self, cx + dx, y_base + dy, SiteMat::CarvedStone);
            }
        }
        // Background shafts use the same carved wall as a player build.
        // Structural columns still need solid foreground stone.
        let shaft = if bg_only { SiteMat::FlutedWall } else { SiteMat::FlutedColumn };
        let shaft_top = y_base + if intact { h - 9 } else { h };
        for ly in (y_base + 5)..shaft_top {
            let t = (ly - y_base) as f32 / full_h.max(1) as f32;
            let cur_hw = (half_w as f32 * (1.0 - 0.14 * t)).round() as i32;
            for dx in -cur_hw..=cur_hw {
                // Jagged diagonal snap across the top if broken.
                if !intact {
                    let slope = if seed & 1 == 0 { dx } else { -dx };
                    let jag = ((hash(&[seed, 0xF01, (cx + dx) as u64]) % 5) as i32) - 2;
                    let limit = shaft_top - 4 + slope / 2 + jag;
                    if ly > limit {
                        continue;
                    }
                }
                put(self, cx + dx, ly, shaft);
            }
        }
        // Carved Doric echinus + abacus capital if unbroken.
        if intact {
            for dy in 0..9 {
                let cw = match dy {
                    0..=1 => half_w,
                    2..=4 => half_w + dy - 1,
                    _ => half_w + 5,
                };
                for dx in -cw..=cw {
                    put(self, cx + dx, y_base + h - 9 + dy, SiteMat::CarvedStone);
                }
            }
        }
    }

    /// A fallen, tilted ancient column drum half-buried in dirt/grass/rubble!
    /// `angle`: radians (`0.0` horizontal, `0.35` gently tilted on a slope).
    fn fallen_drum(&mut self, cx: i32, cy: i32, half_len: i32, radius: i32, angle: f32) {
        let (sa, ca) = angle.sin_cos();
        let bound = half_len + radius + 3;
        for dy in -bound..=bound {
            for dx in -bound..=bound {
                let u = dx as f32 * ca + dy as f32 * sa;
                let v = -dx as f32 * sa + dy as f32 * ca;
                if u.abs() <= half_len as f32 && v.abs() <= radius as f32 {
                    // Slight weathered chipping at both broken ends.
                    let end = (half_len as f32 - u.abs()) < 2.2;
                    if end && ((dx * 7 + dy * 13) & 3) == 0 {
                        continue;
                    }
                    let mat = if v.abs() > radius as f32 - 1.8 { SiteMat::CarvedStone } else { SiteMat::FlutedColumn };
                    self.set_fg(cx + dx, cy + dy, mat);
                }
            }
        }
    }

    /// Ancient weathered Númenórean broken sentinel / crowned stone statue on a
    /// stepped monolith plinth (background carved stone so it looms behind you).
    fn broken_statue(&mut self, cx: i32, y_base: i32, h: i32, seed: u64) {
        // Stepped weathered pedestal.
        for dy in 0..14 {
            let hw = 18 - (dy / 4) * 2;
            for dx in -hw..=hw {
                self.set(cx + dx, y_base + dy, SiteMat::CarvedStone, SiteMat::CarvedStone);
            }
        }
        // Cloaked/robed figure silhouette rising in background stone (broken at upper shoulder).
        let body_y0 = y_base + 14;
        let body_h = (h - 14).max(24);
        let headless = seed % 3 == 0;
        for dy in 0..body_h {
            let t = dy as f32 / body_h as f32;
            let hw = if t < 0.58 {
                (13.0 - t * 3.5) as i32
            } else if t < 0.72 {
                // Rounded weathered cloak shoulders.
                let st = (t - 0.58) / 0.14;
                (10.0 + (st * std::f32::consts::PI).sin() * 3.5) as i32
            } else if !headless {
                let ht = (t - 0.72) / 0.28;
                (7.0 * (1.0 - ht * ht).max(0.0).sqrt()).max(2.0) as i32
            } else {
                0
            };
            for dx in -hw..=hw {
                if t > 0.64 && dx > 4 && (seed & 2 == 0) {
                    continue;
                }
                let mat = if (dx.abs() % 4 == 0) && t < 0.60 { SiteMat::FlutedColumn } else { SiteMat::CarvedStone };
                self.set_bg(cx + dx, body_y0 + dy, mat);
            }
        }
    }

    /// Hand-crafted pixel-art gothic horror courtyard/crypt statues stamped into
    /// `bg` at 2×2 cells per art pixel (~44×92 cells) using multi-material carved
    /// stone (`SculptedStone`, `CryptStone`, `Slate`, `Obsidian`, `Basalt`, `Moss`)
    /// so silhouettes read with true sculptural detail and zero movement snagging!
    /// - `style 0`: **The Weeping Saint** — gaunt draped mourner hiding its hollow face in praying stone hands.
    /// - `style 1`: **The Hooded Reaper** — towering pointed-cowl phantom clutching a tall curved iron scythe.
    /// - `style 2`: **The Fallen Winged Sentinel** — crouched broken-winged angel/gargoyle over a planted greatsword.
    fn eerie_statue(&mut self, cx: i32, y_base: i32, style: u8, seed: u64) {
        // Legend:
        //   'S' = SculptedStone (lit/carved stone drapery & sculpted limbs)
        //   'C' = CryptStone    (weathered masonry pedestal & darker stone body)
        //   'D' = Slate         (deep carved creases, shadow folds, blade)
        //   'O' = Obsidian      (pitch-black hollow face / cowl void)
        //   'I' = Basalt        (wrought iron scythe, chains, sword hilt)
        //   'M' = Moss          (creeping graveyard moss)
        const WEEPING_SAINT: &[&str] = &[
            "..........SS..........",
            ".........SSSS.........",
            "........SSDDSS........",
            ".......SSOOOSSS.......",
            "......SSOOOOOSSS......",
            "......SDOOOOSSDS......",
            ".....MSSOOOOSSSD......",
            ".....SSDOOSSSDDD......",
            "....SSSSSSSDSSDDD.....",
            "....SSDDSSSSSSDDD.....",
            "....SSDSSSSSSSDDD.....",
            "...MSSDDSSSDSSDDDD....",
            "...SSSDDSSSDSSDDDD....",
            "...SSSDDSSSSSDDDDD....",
            "...SSDDSSSSSSSDDDD....",
            "...SSDDSSDDSSSDDDD....",
            "....SDDSSDDSSDDDD.....",
            "....SSDDSSSDSSDDD.....",
            "....SSDDSSSDSSDDD.....",
            "....SSDDSSSDSSDDD.....",
            "....SSDDSSSDSSDDD.....",
            "...SSSDDSSSDSSDDDD....",
            "...SSSDDSSSDSSDDDD....",
            "...SSDDDSSSDSSDDDD....",
            "...SSDDDSSSDSSDDDD....",
            "...SSDDSSSDSSSDDDD....",
            "...SSDDSSSDSSSDDDD....",
            "..MSSDDSSSDSSSDDDD....",
            "..SSDDSSSDSSSDDDDD....",
            "..SSDDSSSDSSSDDDDD....",
            "..SSDDSSSDSSSDDDDD....",
            "..SSDDSSSDSSSDDDDD....",
            "..SSDDSSSDSSSDDDDD....",
            ".MSSDDSSSDSSSDDDDDD...",
            ".CSSSSSSSSSSSSSSSSD...",
            ".MCCCCCCCCCCCCCCCCD...",
            "CCCCCCCCCCCCCCCCCCCC..",
            "CCCCCCCCCCCCCCCCCCCC..",
            "CCCCCCCCCCCCCCCCCCCC..",
            "MCCCCCCCCCCCCCCCCCCCM.",
            "CCCCCCCCCCCCCCCCCCCCCC",
            "CCCCCCCCCCCCCCCCCCCCCC",
        ];

        const HOODED_REAPER: &[&str] = &[
            "..........S.......IIII",
            ".........SS.....IIIII.",
            "........SSS....IIIID..",
            ".......SSSD...IIID....",
            ".......SSSD..IID..I...",
            "......SSSDD.IID...I...",
            "......SSODDDID....I...",
            ".....SSOOODD......I...",
            ".....SOOOOD.......I...",
            "....SSOOOODD......I...",
            "....SSOOOODD......I...",
            "....SSDOODDD......I...",
            "...MSSDDDDDDD.....I...",
            "...SSSDDDDDDDD....I...",
            "..MSSSDSSSDDDDD...I...",
            "..SSSSDDSSSDDDDD..I...",
            "..SSSDDSSSSSDDDD..I...",
            "..SSSDDSSSDSSDDDI.I...",
            "...SSDDSSSDSSDDIIII...",
            "...SSDDSSSDSSDDDD.I...",
            "...SSDDSSSDSSDDDD.I...",
            "...SSDDSSSDSSDDDD.I...",
            "...SSDDSSSDSSDDDD.I...",
            "...SSDDSSSDSSDDDD.I...",
            "...SSDDSSSDSSDDDD.I...",
            "...SSDDSSSDSSDDDD.I...",
            "...SSDDSSSDSSDDDD.I...",
            "..SSSDDSSSDSSDDDD.I...",
            "..SSDDDSSSDSSDDDD.I...",
            "..SSDDSSSDSSSDDDD.I...",
            "..SSDDSSSDSSSDDDD.I...",
            "..SSDDSSSDSSSDDDD.I...",
            "..SSDDSSSDSSSDDDD.I...",
            "..SSDDSSSDSSSDDDD.I...",
            ".MSSDDSSSDSSSDDDDDIM..",
            ".CSSSSSSSSSSSSSSSSDC..",
            ".MCCCCCCCCCCCCCCCCDC..",
            "CCCCCCCCCCCCCCCCCCCC..",
            "CCCCCCCCCCCCCCCCCCCC..",
            "MCCCCCCCCCCCCCCCCCCCM.",
            "CCCCCCCCCCCCCCCCCCCCCC",
            "CCCCCCCCCCCCCCCCCCCCCC",
        ];

        const WINGED_SENTINEL: &[&str] = &[
            "..SS........................",
            ".SSSS.......................",
            ".SSSDSS.....................",
            "SSSDDSSS....................",
            "SSSDDDSSS...................",
            "SSDDSSDDSS......SS..........",
            ".SSDDSSDDSS....SSSS.........",
            ".SSDDSSDDSSS..SSOOSS........",
            "..SSDDSSDDSS.SSOOOSSD.......",
            "..SSDDSSDDSS.SSOOSSDD.......",
            "...SSDDSSDDSSSSSSSDDD.SS....",
            "...SS.SDDSSDDSSSSDDDDSSSS...",
            "....S..SDDSSDDSSSDDDDSSDD...",
            ".......SSDDSSDDSSSDDDSSDD...",
            "........SSDDSSSDSSDDDDDD....",
            "........SSDDSSSDSSDDDDD.....",
            ".........SDDSSSDSSDDDD......",
            ".........SSDDSSIIISDDD......",
            ".........SSDDIIIIIIIDD......",
            ".........SSDDSSIIISDDD......",
            ".........SSDDSSSDSSDDD......",
            "........SSSDDSSSDSSDDD......",
            "........SSDDSSSDDSSDDD......",
            "........SSDDSSSDDSSDDD......",
            "........SSDDSSSDDSSDDD......",
            "........SSDDSSSDDSSDDD......",
            ".......MSSDDSSSDDSSDDDD.....",
            ".......SSDDSSSDDDSSDDDD.....",
            ".......SSDDSSSDDDSSDDDD.....",
            ".......SSDDSSSDDDSSDDDD.....",
            ".......SSDDSSSDDDSSDDDD.....",
            ".......SSDDSSSDDDSSDDDD.....",
            "......MSSDDSSSDDDSSDDDDD....",
            "......CSSSSSSSSSSSSSSSSD....",
            "......MCCCCCCCCCCCCCCCCD....",
            ".....CCCCCCCCCCCCCCCCCCCC...",
            ".....CCCCCCCCCCCCCCCCCCCC...",
            "....MCCCCCCCCCCCCCCCCCCCCM..",
            "....CCCCCCCCCCCCCCCCCCCCCC..",
            "....CCCCCCCCCCCCCCCCCCCCCC..",
        ];

        let art = match style % 3 {
            0 => WEEPING_SAINT,
            1 => HOODED_REAPER,
            _ => WINGED_SENTINEL,
        };
        let flip = (seed & 1) == 1 && style % 3 == 2;
        let rows = art.len() as i32;
        let cols = art[0].len() as i32;
        let ox = cx - cols;
        for (ri, row) in art.iter().enumerate() {
            let py_base = y_base + (rows - 1 - ri as i32) * 2;
            for (ci, ch) in row.chars().enumerate() {
                let mat = match ch {
                    'S' => SiteMat::SculptedStone,
                    'C' => SiteMat::CryptStone,
                    'D' => SiteMat::Slate,
                    'O' => SiteMat::Obsidian,
                    'I' => SiteMat::Basalt,
                    'M' => SiteMat::Moss,
                    _ => continue,
                };
                let cidx = if flip { cols - 1 - ci as i32 } else { ci as i32 };
                let px_base = ox + cidx * 2;
                for dy in 0..2 {
                    for dx in 0..2 {
                        // Subtle organic weathering at mossy/stone edges
                        if mat == SiteMat::Moss && ((px_base + dx + py_base + dy) & 3) == 0 {
                            self.set_bg(px_base + dx, py_base + dy, SiteMat::SculptedStone);
                        } else {
                            self.set_bg(px_base + dx, py_base + dy, mat);
                        }
                    }
                }
            }
        }
    }

    /// Towering gothic courtyard gate archway rendered in `bg` using real
    /// weathered `CryptStone` masonry piers, `SculptedStone` arch voussoirs,
    /// wrought-iron `Basalt` portcullis teeth overhead, and creeping moss/webs.
    fn courtyard_gate(&mut self, cx: i32, y_base: i32) {
        for side in [-1i32, 1] {
            let px = cx + side * 36;
            // Stepped weathered masonry plinth + tall brick pier.
            for ly in y_base..(y_base + 12) {
                for dx in -14..=14 {
                    self.set_bg(px + dx, ly, SiteMat::CryptStone);
                }
            }
            for ly in (y_base + 12)..(y_base + 118) {
                for dx in -11i32..=11 {
                    // Slight organic stone edge chipping near top of piers.
                    if ly > y_base + 98 && dx.abs() == 11 && ((ly + px) % 5 == 0) {
                        continue;
                    }
                    self.set_bg(px + dx, ly, SiteMat::CryptStone);
                }
            }
            // Carved stone cornice band beneath spire cap.
            for ly in (y_base + 116)..(y_base + 122) {
                for dx in -13..=13 {
                    self.set_bg(px + dx, ly, SiteMat::SculptedStone);
                }
            }
            // Pointed gothic dark-slate pinnacle atop each gate pier.
            for dy in 0..28 {
                let hw = ((28 - dy) * 9 / 28).max(1);
                for dx in -hw..=hw {
                    self.set_bg(px + dx, y_base + 122 + dy, SiteMat::Slate);
                }
            }
            // Iron finial spike on spire peak.
            for dy in 0..8 {
                self.set_bg(px, y_base + 150 + dy, SiteMat::Basalt);
            }
        }
        // Overhead pointed stone arch spanning the courtyard entrance (`CryptStone` + `SculptedStone` trim).
        for dx in -36i32..=36 {
            if let Some(inner) = Self::arch_y(dx, 26, 62, 88) {
                let top = y_base + 106 + if dx.abs() < 12 { 6 - dx.abs() / 2 } else { 0 };
                for ly in (y_base + inner)..top {
                    let is_voussoir = ly < y_base + inner + 6 || ly >= top - 4;
                    self.set_bg(cx + dx, ly, if is_voussoir { SiteMat::SculptedStone } else { SiteMat::CryptStone });
                }
                // Rusted wrought-iron portcullis spikes hanging from the top of the archway!
                if dx.abs() <= 22 && dx.rem_euclid(6) == 0 {
                    let tooth_len = 10 + (dx.abs() % 5);
                    for dy in 1..=tooth_len {
                        self.set_bg(cx + dx, y_base + inner - dy, SiteMat::Basalt);
                    }
                }
                // Creeping moss & cobwebs along upper arch edge.
                if (dx + 7).rem_euclid(9) == 0 {
                    for dy in 0..5 {
                        self.set_bg(cx + dx, top - dy, SiteMat::Moss);
                    }
                }
            }
        }
    }

    /// Low crumbling mossy stone parapet & rusted wrought-iron spear fence in `bg`,
    /// tying the courtyard together into cohesive gothic estate grounds (zero snagging!).
    fn courtyard_fence(&mut self, x0: i32, x1: i32, y_base: i32, seed: u64) {
        for lx in x0..x1 {
            // Broken undulating stone dwarf-wall (10–20 cells tall, with crumbled gaps).
            let wave = (hash(&[seed, 0xFE1, (lx / 14) as u64]) % 11) as i32;
            let gap = (hash(&[seed, 0xFE2, (lx / 28) as u64]) % 10) == 0;
            let wall_h = if gap { 6 + (wave % 4) } else { 14 + wave / 2 };
            for dy in 0..wall_h {
                if self.get_bg(lx, y_base + dy) == SiteMat::Air || self.get_bg(lx, y_base + dy) == SiteMat::Keep {
                    let mat = if dy == wall_h - 1 && (hash(&[seed, 0xFE3, lx as u64]) % 3 == 0) {
                        SiteMat::Moss
                    } else if dy >= wall_h - 3 {
                        SiteMat::SculptedStone
                    } else {
                        SiteMat::CryptStone
                    };
                    self.set_bg(lx, y_base + dy, mat);
                }
            }
            // Wrought-iron spear pickets rising above the wall every 9 cells (some bent/broken!).
            if !gap && lx.rem_euclid(9) == 0 {
                let broken = (hash(&[seed, 0xFE4, lx as u64]) % 5) == 0;
                let h_iron = if broken { 12 + (hash(&[seed, 0xFE5, lx as u64]) % 10) as i32 } else { 28 };
                let lean = if broken { ((hash(&[seed, 0xFE6, lx as u64]) % 3) as i32) - 1 } else { 0 };
                for dy in 0..h_iron {
                    let px = lx + (dy * lean) / 14;
                    if self.get_bg(px, y_base + wall_h + dy) == SiteMat::Air {
                        self.set_bg(px, y_base + wall_h + dy, SiteMat::Basalt);
                    }
                }
                // Cross-bar & gothic spearhead finial on intact pickets.
                if !broken {
                    for dx in -4..=4 {
                        if self.get_bg(lx + dx, y_base + wall_h + 20) == SiteMat::Air {
                            self.set_bg(lx + dx, y_base + wall_h + 20, SiteMat::Basalt);
                        }
                    }
                    if self.get_bg(lx - 1, y_base + wall_h + h_iron - 3) == SiteMat::Air {
                        self.set_bg(lx - 1, y_base + wall_h + h_iron - 3, SiteMat::Basalt);
                    }
                    if self.get_bg(lx + 1, y_base + wall_h + h_iron - 3) == SiteMat::Air {
                        self.set_bg(lx + 1, y_base + wall_h + h_iron - 3, SiteMat::Basalt);
                    }
                }
            }
        }
    }

    /// Gnarled, leafless dead twisted tree rendered purely in `bg` (`Timber` +
    /// hanging moss/cobweb wisps) for eerie gothic courtyard silhouettes.
    fn dead_tree(&mut self, cx: i32, y_base: i32, h: i32, lean_dir: i32, seed: u64) {
        // Flared gnarled roots & curved trunk.
        for dy in 0..h {
            let t = dy as f32 / h.max(1) as f32;
            let curve = ((t * std::f32::consts::PI * 1.1).sin() * 9.0 * lean_dir as f32) as i32;
            let hw = if dy < 10 {
                (7 - dy / 2).max(3)
            } else {
                ((5.0 * (1.0 - t * 0.72)).round() as i32).max(1)
            };
            for dx in -hw..=hw {
                let lx = cx + curve + dx;
                if self.get_bg(lx, y_base + dy) == SiteMat::Air {
                    self.set_bg(lx, y_base + dy, SiteMat::Timber);
                }
            }
        }
        // Crooked forked leafless branches reaching outward & upward.
        let branches: [(f32, i32, i32, i32); 5] = [
            (0.48, -1, 34, 22),
            (0.60, 1, 38, 26),
            (0.74, -1, 28, 24),
            (0.84, 1, 24, 20),
            (0.95, lean_dir, 18, 22),
        ];
        for (bi, &(frac, dir, blen, brise)) in branches.iter().enumerate() {
            let sy = (h as f32 * frac) as i32;
            let scurve = ((frac * std::f32::consts::PI * 1.1).sin() * 9.0 * lean_dir as f32) as i32;
            let sx = cx + scurve;
            for step in 0..blen {
                let u = step as f32 / blen as f32;
                let bx = sx + dir * step;
                let kink = if step > blen / 2 { ((hash(&[seed, bi as u64, 0x77]) % 5) as i32) - 2 } else { 0 };
                let by = y_base + sy + ((u * brise as f32) + (u * u * 8.0)) as i32 + kink;
                let thick = if u < 0.45 { 2 } else { 1 };
                for d in 0..thick {
                    if self.get_bg(bx, by + d) == SiteMat::Air {
                        self.set_bg(bx, by + d, SiteMat::Timber);
                    }
                }
                // Secondary twig + occasional hanging moss/cobweb wisp!
                if step == (blen * 3) / 5 {
                    for tw in 0..12 {
                        let tx = bx + dir * (tw / 2);
                        let ty = by + tw;
                        if self.get_bg(tx, ty) == SiteMat::Air {
                            self.set_bg(tx, ty, SiteMat::Timber);
                        }
                    }
                }
                if step > 10 && step % 11 == 0 && (hash(&[seed, bx as u64, by as u64]) % 2 == 0) {
                    let drop = 5 + (hash(&[seed, 0x79, bx as u64]) % 9) as i32;
                    for d in 1..=drop {
                        if self.get_bg(bx, by - d) == SiteMat::Air {
                            self.set_bg(bx, by - d, SiteMat::Moss);
                        }
                    }
                }
            }
        }
    }

    /// Weathered leaning gravestone in `bg` using 3D-shaded `SculptedStone` + moss cap.
    fn gravestone(&mut self, cx: i32, y_base: i32, h: i32, tilt: i32) {
        for dy in 0..h {
            let lean = (dy * tilt) / h.max(1);
            let hw = if dy > h - 5 { 4 - (dy - (h - 5)) / 2 } else { 5 };
            for dx in -hw..=hw {
                let mat = if dy == h - 1 && dx <= 0 { SiteMat::Moss } else { SiteMat::SculptedStone };
                self.set_bg(cx + dx + lean, y_base + dy, mat);
            }
        }
    }

    /// Block-aligned walkable wooden doorway (`SiteMat::Door`, 8×48 cells =
    /// 1×6 blocks) with a wide 32×56 cleared corridor frame on both sides so
    /// `auto_doors` always opens it cleanly as you walk up AND blocks Player
    /// LOS completely while shut!
    /// Requires `self.x0 % 8 == 0` and `self.y0 % 8 == 0`.
    fn wooden_door(&mut self, lx_center: i32, y_floor: i32, bg_mat: SiteMat) {
        let bx = (lx_center / 8) * 8;
        let by = (y_floor / 8) * 8;
        // Clear generous 5-block-wide × 7-block-tall walking passage across the wall
        // (16 cells clear on both sides so even double-thick room walls never brick a door!).
        // Only fill `bg` inside the doorway jamb (`bx..bx+8`) so exterior doors
        // never protrude a dark background rectangle out into open air!
        for lx in (bx - 16)..(bx + 24) {
            for ly in by..(by + 56) {
                self.set_fg(lx, ly, SiteMat::Air);
                if bg_mat != SiteMat::Keep && lx >= bx && lx < bx + 8 && self.get_bg(lx, ly) == SiteMat::Keep {
                    self.set_bg(lx, ly, bg_mat);
                }
            }
        }
        // Solid stone floor directly under the door & solid lintel directly above!
        for lx in (bx - 16)..(bx + 24) {
            for ly in (by - 8)..by {
                self.set_fg(lx, ly, SiteMat::CryptStone);
            }
        }
        for lx in bx..(bx + 8) {
            for ly in (by + 48)..(by + 56) {
                self.set_fg(lx, ly, SiteMat::CryptStone);
            }
        }
        // Exact 1×6 block wooden door leaf (`SiteMat::Door`).
        for lx in bx..(bx + 8) {
            for ly in by..(by + 48) {
                self.set_fg(lx, ly, SiteMat::Door);
            }
        }
    }

    /// Pale weathered stone doorway for the Ruined Citadel (`Ashlar` threshold
    /// & sculpted lintel, exact 1×6 block `SiteMat::Door` leaf).
    fn citadel_door(&mut self, lx_center: i32, y_floor: i32, bg_mat: SiteMat) {
        let bx = (lx_center / 8) * 8;
        let by = (y_floor / 8) * 8;
        for lx in (bx - 16)..(bx + 24) {
            for ly in by..(by + 56) {
                self.set_fg(lx, ly, SiteMat::Air);
                if bg_mat != SiteMat::Keep && lx >= bx && lx < bx + 8 && self.get_bg(lx, ly) == SiteMat::Keep {
                    self.set_bg(lx, ly, bg_mat);
                }
            }
        }
        for lx in (bx - 16)..(bx + 24) {
            for ly in (by - 8)..by {
                self.set_fg(lx, ly, SiteMat::Ashlar);
            }
        }
        for lx in bx..(bx + 8) {
            for ly in (by + 48)..(by + 56) {
                self.set_fg(lx, ly, SiteMat::SculptedStone);
            }
        }
        for lx in bx..(bx + 8) {
            for ly in by..(by + 48) {
                self.set_fg(lx, ly, SiteMat::Door);
            }
        }
    }

    /// Stepped Gothic machicolated / corbeled battlement parapet (overhanging
    /// sculpted stone corbels beneath weathered crenellations).
    fn corbeled_battlement(&mut self, x0: i32, x1: i32, y: i32, merlon: i32, gap: i32, h: i32, mat: SiteMat, seed: u64) {
        // Stepped stone corbel overhang under parapet walk.
        self.rect(x0 - 2, y - 9, x1 + 2, y - 5, SiteMat::SculptedStone, SiteMat::SculptedStone);
        self.rect(x0 - 4, y - 5, x1 + 4, y, mat, mat);
        // Parapet merlons with subtle weathered variation (some chipped slightly shorter).
        let step = (merlon + gap).max(2);
        for lx in x0..x1 {
            let slot = (lx - x0).div_euclid(step);
            let off = (lx - x0).rem_euclid(step);
            if off < merlon {
                let chip = (hash(&[seed, 0xB477, slot as u64]) % 5) as i32;
                let mh = (h - if chip == 0 { 4 } else { 0 }).max(4);
                for dy in 0..mh {
                    // Slight chamfered merlon cap so battlements don't look like raw LEGO teeth.
                    if dy >= mh - 2 && (off == 0 || off == merlon - 1) {
                        continue;
                    }
                    self.set(lx, y + dy, mat, mat);
                }
            }
        }
    }

    /// Monumental pointed Gothic stone arcade pier & vaulted rib arch rendered
    /// strictly in `bg` (used under open-air ramparts, in the soaring Great Hall
    /// nave, and along the East Cloister so architecture towers behind combat
    /// without blocking movement!).
    fn citadel_arcade_arch(&mut self, cx: i32, y_base: i32, half_w: i32, spring_h: i32, apex_h: i32, pier_w: i32, top_y: i32, stone: SiteMat, trim: SiteMat) {
        for side in [-1i32, 1] {
            let px0 = cx + side * (half_w + pier_w / 2) - pier_w / 2;
            let px1 = px0 + pier_w;
            // Stepped plinth base + tall shaft in `bg`.
            for ly in y_base..(y_base + 10) {
                for lx in (px0 - 3)..(px1 + 3) {
                    self.set_bg(lx, ly, trim);
                }
            }
            for ly in (y_base + 10)..top_y {
                for lx in px0..px1 {
                    let edge = lx <= px0 + 1 || lx >= px1 - 2;
                    self.set_bg(lx, ly, if edge { trim } else { stone });
                }
            }
        }
        // Pointed Gothic spandrel & moulded voussoir arch ring overhead in `bg`.
        for dx in -(half_w + 2)..=(half_w + 2) {
            if let Some(inner) = Self::arch_y(dx, half_w, spring_h, apex_h) {
                for ly in (y_base + inner)..top_y {
                    let ring = ly < y_base + inner + 5;
                    self.set_bg(cx + dx, ly, if ring { trim } else { stone });
                }
            }
        }
    }

    /// Tall weathered stone bell silhouette suspended in `bg` inside a Gothic belfry.
    fn hanging_bell_bg(&mut self, cx: i32, y_top: i32) {
        // Heavy timber headstock beam.
        for lx in (cx - 18)..=(cx + 18) {
            for ly in (y_top - 6)..y_top {
                self.set_bg(lx, ly, SiteMat::Timber);
            }
        }
        // Flared dark iron/bronze bell profile.
        for dy in 0..30 {
            let t = dy as f32 / 29.0;
            let hw = (4.5 + t * t * 13.5).round() as i32;
            for dx in -hw..=hw {
                let rim = dy >= 26 || dx.abs() >= hw - 1;
                self.set_bg(cx + dx, y_top - 6 - dy, if rim { SiteMat::SculptedStone } else { SiteMat::Basalt });
            }
        }
        // Hanging iron clapper.
        for dy in 0..7 {
            for dx in -2..=2 {
                if dx * dx + (dy - 4) * (dy - 4) <= 6 {
                    self.set_bg(cx + dx, y_top - 36 - dy, SiteMat::Basalt);
                }
            }
        }
    }

    /// Towering Gothic cathedral pipe organ silhouette in `bg` (oak console +
    /// tall stepped rank of pale tarnished pipes, a few bent/snapped with age).
    fn pipe_organ_bg(&mut self, cx: i32, y_base: i32, half_w: i32, h: i32, seed: u64) {
        // Carved oak organ case base (`y_base .. y_base + 24`).
        for ly in y_base..(y_base + 24) {
            for dx in -half_w..=half_w {
                let trim = ly >= y_base + 21 || dx.abs() >= half_w - 2;
                self.set_bg(cx + dx, ly, if trim { SiteMat::Timber } else { SiteMat::WoodWall });
            }
        }
        // Stepped vertical rank of organ pipes rising symmetrically to a cathedral peak!
        let mut dx = -half_w + 3;
        while dx <= half_w - 3 {
            let frac = 1.0 - (dx.abs() as f32 / half_w.max(1) as f32);
            let broken = (hash(&[seed, 0x096A, dx as u64]) % 7) == 0;
            let ph = ((24.0 + (h - 24) as f32 * (0.45 + 0.55 * frac)) as i32) - if broken { 14 } else { 0 };
            for dy in 24..ph.max(28) {
                self.set_bg(cx + dx, y_base + dy, SiteMat::SculptedStone);
                self.set_bg(cx + dx + 1, y_base + dy, SiteMat::CarvedStone);
                if dx + 2 <= half_w - 2 {
                    self.set_bg(cx + dx + 2, y_base + dy, SiteMat::Slate);
                }
            }
            dx += 4;
        }
    }

    /// Giant broken clocktower gear wheel in `bg` (toothed rim, spoked hub,
    /// weathered iron/bronze `Basalt` + `SculptedStone` trim).
    fn clockwork_gear_bg(&mut self, cx: i32, cy: i32, r: i32) {
        let outer = r + 5;
        for dy in -outer..=outer {
            for dx in -outer..=outer {
                let d = ((dx * dx + dy * dy) as f32).sqrt();
                let ang = (dy as f32).atan2(dx as f32);
                let tooth = ((ang * 12.0).sin() > 0.25) && d >= (r - 1) as f32 && d <= outer as f32;
                let rim = d >= (r - 5) as f32 && d <= r as f32;
                let hub = d <= 7.0 && d >= 3.0;
                let spoke = d < (r - 4) as f32 && d > 6.0 && (dx.abs() <= 2 || dy.abs() <= 2 || (dx.abs() - dy.abs()).abs() <= 2);
                if tooth || rim || hub || spoke {
                    let mat = if tooth || (rim && d >= (r - 2) as f32) || hub {
                        SiteMat::Sandstone
                    } else if spoke {
                        SiteMat::CarvedStone
                    } else {
                        SiteMat::SculptedStone
                    };
                    self.set_bg(cx + dx, cy + dy, mat);
                }
            }
        }
    }

    /// Clean vertical stair-shaft connecting `y_bot` up to `y_top` with
    /// staggered one-way wooden platforms every 38 cells (well within a single
    /// jump!). Never overwrites upper rooms' background walls or punches
    /// through pitched roofs!
    fn stair_shaft(&mut self, x0: i32, x1: i32, y_bot: i32, y_top: i32, bg: SiteMat) {
        self.stair_shaft_with_headroom(x0, x1, y_bot, y_top, 44, bg);
    }

    fn stair_shaft_with_headroom(&mut self, x0: i32, x1: i32, y_bot: i32, y_top: i32, headroom: i32, bg: SiteMat) {
        for ly in y_bot..(y_top + headroom) {
            for lx in x0..x1 {
                self.set_fg(lx, ly, SiteMat::Air);
                if bg != SiteMat::Keep && (ly < y_top + 2 || (self.get_bg(lx, ly) == SiteMat::Keep && ly < y_top + 24)) {
                    self.set_bg(lx, ly, bg);
                }
            }
        }
        let mid = (x0 + x1) / 2;
        let mut y = y_bot + 38;
        let mut side = 0;
        while y < y_top + 4 {
            if side % 2 == 0 {
                self.platform(x0 + 2, mid + 14, y);
            } else {
                self.platform(mid - 14, x1 - 2, y);
            }
            y += 38;
            side += 1;
        }
        // Top landing platform bridging smoothly across the hatch.
        if headroom > 0 {
            self.platform(x0, x1, y_top - 4);
        }
    }

    fn lancet_window(&mut self, cx: i32, y_base: i32, half_w: i32, h: i32, frame: SiteMat, glass: SiteMat) {
        let spring = (h * 65) / 100;
        let ohw = half_w + 3;
        for dx in -ohw..=ohw {
            if let Some(outer_top) = Self::arch_y(dx, ohw, spring, h + 3) {
                let inner_top = Self::arch_y(dx, half_w, spring, h).unwrap_or(0);
                for dy in -2..outer_top {
                    let is_inner = dx.abs() <= half_w && dy >= 0 && dy < inner_top;
                    if is_inner {
                        let mullion = half_w >= 5 && dx.abs() <= 1 && dy < inner_top - 4;
                        let transom = h >= 34 && (dy - spring / 2).abs() <= 1;
                        self.set_bg(cx + dx, y_base + dy, if mullion || transom { frame } else { glass });
                    } else if dy >= -2 {
                        self.set_bg(cx + dx, y_base + dy, frame);
                    }
                }
            }
        }
    }

    fn rose_window(&mut self, cx: i32, cy: i32, r: i32, frame: SiteMat, glass: SiteMat) {
        let outer = r + 3;
        for dy in -outer..=outer {
            for dx in -outer..=outer {
                let d2 = dx * dx + dy * dy;
                if d2 > outer * outer {
                    continue;
                }
                if d2 >= (r - 1) * (r - 1) || d2 <= 16 {
                    self.set_bg(cx + dx, cy + dy, frame);
                } else {
                    let spoke = dx.abs() <= 1 || dy.abs() <= 1 || (dx.abs() - dy.abs()).abs() <= 1;
                    let inner_ring = (d2 - (r * r / 3)).abs() < r * 2;
                    self.set_bg(cx + dx, cy + dy, if spoke || inner_ring { frame } else { glass });
                }
            }
        }
    }

    fn pitched_roof(&mut self, x0: i32, x1: i32, y_eave: i32, peak_h: i32, overhang: i32, roof: SiteMat, gable_bg: SiteMat, beam: SiteMat) {
        let cx = (x0 + x1) / 2;
        let half = ((x1 - x0) / 2).max(1);
        let thick = 8;
        for lx in (x0 - overhang)..=(x1 + overhang) {
            let d = (lx - cx).abs();
            let top = y_eave + peak_h - (d * peak_h) / (half + overhang).max(1);
            let bot = (top - thick).max(y_eave - 3);
            if lx >= x0 && lx < x1 && bot > y_eave {
                for ly in y_eave..bot {
                    self.set(lx, ly, SiteMat::Air, gable_bg);
                }
            }
            for ly in bot..=top {
                let mat = if ly <= bot + 1 && lx >= x0 - 2 && lx < x1 + 2 { beam } else { roof };
                self.set(lx, ly, mat, mat);
            }
        }
        for dy in 1..=9 {
            let w = if dy < 4 { 2 } else { 1 };
            for dx in -w..=w {
                self.set(cx + dx, y_eave + peak_h + dy, roof, roof);
            }
        }
    }

    fn roof_underside(x0: i32, x1: i32, y_eave: i32, peak_h: i32, overhang: i32, lx: i32) -> i32 {
        let cx = (x0 + x1) / 2;
        let half = ((x1 - x0) / 2).max(1);
        let d = (lx - cx).abs();
        let top = y_eave + peak_h - (d * peak_h) / (half + overhang).max(1);
        top - 9
    }

    fn buttress(&mut self, x_wall: i32, y_base: i32, h: i32, dir: i32, w: i32, mat: SiteMat) {
        for dy in 0..h {
            let tier = (dy * 3) / h.max(1);
            let cur_w = (w - tier * (w / 3).max(2)).max(4);
            for s in 0..cur_w {
                self.set(x_wall + dir * s, y_base + dy, mat, mat);
            }
        }
    }

    fn battlement(&mut self, x0: i32, x1: i32, y: i32, merlon: i32, gap: i32, h: i32, mat: SiteMat) {
        let step = (merlon + gap).max(2);
        self.rect(x0 - 2, y - 5, x1 + 2, y, mat, mat);
        for lx in x0..x1 {
            if (lx - x0).rem_euclid(step) < merlon {
                for dy in 0..h {
                    self.set(lx, y + dy, mat, mat);
                }
            }
        }
    }

    /// Subtle dark background bookshelves for mansion libraries (zero movement obstruction).
    fn bg_bookshelf(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        for ly in y0..y1 {
            let shelf = (ly - y0) % 14 < 2 || ly == y1 - 1;
            for lx in x0..x1 {
                let side = lx < x0 + 2 || lx >= x1 - 2;
                let mat = if shelf || side {
                    SiteMat::Timber
                } else if ((lx / 3 + (ly / 14) * 7) % 5) == 0 {
                    SiteMat::StoneWall // missing book gap!
                } else {
                    SiteMat::WoodWall
                };
                self.set_bg(lx, ly, mat);
            }
        }
    }

    /// Dark background recessed gothic wall niche (for corridors & ossuaries).
    fn bg_niche(&mut self, cx: i32, y0: i32, hw: i32, h: i32, frame: SiteMat, inside: SiteMat) {
        let spring = (h * 65) / 100;
        for dx in -(hw + 2)..=(hw + 2) {
            if let Some(outer) = Self::arch_y(dx, hw + 2, spring, h + 2) {
                let inner = Self::arch_y(dx, hw, spring, h).unwrap_or(0);
                for dy in 0..outer {
                    let m = if dx.abs() <= hw && dy < inner { inside } else { frame };
                    self.set_bg(cx + dx, y0 + dy, m);
                }
            }
        }
    }

    fn platform(&mut self, x0: i32, x1: i32, y: i32) {
        for lx in x0..x1 {
            for dy in 0..4 {
                self.set_fg(lx, y + dy, SiteMat::Platform);
            }
        }
    }

    fn stair_run(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, mat: SiteMat) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let steps = (dy.abs() / 4).max(1);
        for s in 0..=steps {
            let sy = y0 + (dy * s) / steps;
            let sx0 = x0 + (dx * s) / (steps + 1);
            let sx1 = x0 + (dx * (s + 1)) / (steps + 1);
            let (lo, hi) = (sx0.min(sx1), sx0.max(sx1));
            for lx in lo..=hi {
                for t in 0..4 {
                    self.set_fg(lx, sy - t, mat);
                }
            }
        }
    }

    /// A braced timber bent behind the player. Span the posts with a
    /// continuous lintel so the braces actually meet what they carry.
    fn shoring(&mut self, posts: &[i32], floor: i32, beam: i32) {
        let wood = SiteMat::Timber;
        self.rect_bg(posts[0] - 12, beam - 7, posts[posts.len() - 1] + 12, beam, wood);
        for (j, &x) in posts.iter().enumerate() {
            self.rect_bg(x - 4, floor, x + 4, beam, wood);
            self.rect_bg(x - 8, beam - 11, x + 8, beam - 7, wood);
            self.rect_bg(x - 6, floor, x + 6, floor + 6, SiteMat::CrackedStone);
            for side in [-1, 1] {
                if (j == 0 && side < 0) || (j + 1 == posts.len() && side > 0) {
                    continue;
                }
                for d in 2..=28 {
                    let u = x + side * d;
                    self.rect_bg(u - 2, beam - 35 + d, u + 3, beam - 31 + d, wood);
                }
            }
        }
    }

    /// A ragged opening in the rear wall onto the deeper parallax layers.
    /// No foreground cells change, including the ledge around the shaft.
    fn rock_cut(&mut self, seed: u64, cx: i32, cy: i32, rx: i32, ry: i32) {
        for dy in -ry..=ry {
            for dx in -rx..=rx {
                let (x, y) = (cx + dx, cy + dy);
                let rough = |scale| (hash(&[seed, (x / scale) as u64, (y / scale) as u64]) % 100) as f32 * 0.001;
                let d = (dx as f32 / rx as f32).powi(2) + (dy as f32 / ry as f32).powi(2) + rough(19) * 2.8 + rough(5);
                if d < 1.0 {
                    self.set_bg(x, y, if d < 0.79 { SiteMat::Air } else { SiteMat::Slate });
                }
            }
        }
    }

    fn vaulted_chamber(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, wall_t: i32, arch_drop: i32, wall: SiteMat, bg: SiteMat) {
        self.rect(x0, y0, x1, y1, wall, wall);
        let ix0 = x0 + wall_t;
        let ix1 = x1 - wall_t;
        let iy0 = y0 + wall_t;
        let iy1 = y1 - wall_t;
        self.rect(ix0, iy0, ix1, iy1, SiteMat::Air, bg);
        let r = arch_drop.min((ix1 - ix0) / 3).min((iy1 - iy0) / 2);
        for dy in 0..r {
            let t = 1.0 - dy as f32 / r.max(1) as f32;
            let inset = ((r as f32) * (1.0 - (1.0 - t * t).sqrt())).round() as i32;
            let ly = iy1 - 1 - dy;
            for k in 0..inset {
                self.set(ix0 + k, ly, wall, wall);
                self.set(ix1 - 1 - k, ly, wall, wall);
            }
        }
    }

    /// Break jagged natural cavern rock, dirt, and gravel organically THROUGH an
    /// underground dungeon wall/ceiling so subterranean halls feel swallowed by earth!
    fn cave_intrusion(&mut self, seed: u64, cx: i32, cy: i32, rx: i32, ry: i32, mat: SiteMat) {
        for dy in -ry..=ry {
            for dx in -rx..=rx {
                let nx = dx as f32 / rx.max(1) as f32;
                let ny = dy as f32 / ry.max(1) as f32;
                let jag = ((hash(&[seed, 0xCA7E, ((cx + dx) / 4) as u64, ((cy + dy) / 4) as u64]) % 100) as f32 / 100.0) * 0.42;
                if nx * nx + ny * ny + jag < 1.0 {
                    let cur = self.get_fg(cx + dx, cy + dy);
                    if cur != SiteMat::Keep {
                        self.set_fg(cx + dx, cy + dy, mat);
                    }
                }
            }
        }
    }

    /// Organic weathering, edge softening (kills sharp 90° LEGO corners!),
    /// mixed stone patina, roof collapse + fallen rubble cones, moss/vines,
    /// cobwebs strictly in true room corners, and floating-crumb pruning.
    fn weather(&mut self, seed: u64, cfg: Weather) {
        let mut rng = Rng::seeded(&[seed, 0xA9E_517E]);
        let unit = |r: &mut Rng| r.next_u32() as f32 / u32::MAX as f32;
        let pick_i32 = |r: &mut Rng, lo: i32, hi: i32| lo + (r.next_u32() % (hi - lo).max(1) as u32) as i32;

        // 1. Roof / top collapse breaches + fallen cellular rubble piles below.
        if cfg.collapse > 0.0 {
            let mut breaches: Vec<(i32, i32, i32)> = Vec::new();
            let mut lx = 8;
            while lx < self.w - 8 {
                if unit(&mut rng) < cfg.collapse {
                    let bw = pick_i32(&mut rng, 12, 34);
                    let bd = pick_i32(&mut rng, 14, 38);
                    breaches.push((lx, (lx + bw).min(self.w - 4), bd));
                    lx += bw + pick_i32(&mut rng, 20, 48);
                } else {
                    lx += 10;
                }
            }
            for (bx0, bx1, depth) in breaches {
                let cx = (bx0 + bx1) / 2;
                let half = ((bx1 - bx0) / 2).max(1);
                let mut dropped = 0i32;
                for x in bx0..bx1 {
                    let Some(top_y) = (cfg.collapse_y0..self.h).rev().find(|&y| self.get_fg(x, y).is_solid()) else {
                        continue;
                    };
                    let d = (x - cx).abs() as f32 / half as f32;
                    let jag = (hash(&[seed, 0xB1, x as u64]) % 7) as i32 - 3;
                    let cut = ((depth as f32) * (1.0 - d * d) + jag as f32).max(2.0) as i32;
                    for y in (top_y - cut).max(cfg.collapse_y0)..=top_y {
                        if self.get_fg(x, y).is_solid() {
                            self.set(x, y, SiteMat::Air, SiteMat::Keep);
                            dropped += 1;
                        }
                    }
                }
                if dropped > 14 {
                    let mound_h = (dropped / (bx1 - bx0).max(1) / 2).clamp(3, 14);
                    for x in (bx0 - 6).max(2)..(bx1 + 6).min(self.w - 2) {
                        let d = ((x - cx).abs() as f32 / (half + 6).max(1) as f32).min(1.0);
                        let h_here = ((mound_h as f32) * (1.0 - d * d)).round() as i32;
                        if h_here <= 0 {
                            continue;
                        }
                        if let Some(floor_y) = (4..cfg.collapse_y0).rev().find(|&y| self.get_fg(x, y).is_solid() && self.get_fg(x, y + 1) == SiteMat::Air) {
                            // Never pile collapse rubble directly in front of a doorway!
                            let near_door = (-18..=18).any(|dx| self.get_fg(x + dx, floor_y + 4) == SiteMat::Door);
                            // Roof rubble must not bury furniture or a chest before
                            // the player even visits. Spawn positions are world cells.
                            let furnished = self.spawns.iter().any(|&(sx, sy, what)| {
                                matches!(what, Spawn::Station(_) | Spawn::Chest)
                                    && (sx - self.x0 - x).abs() <= 24
                                    && (floor_y + 1..=floor_y + h_here).contains(&(sy - self.y0))
                            });
                            if near_door || furnished {
                                continue;
                            }
                            for dy in 1..=h_here {
                                if self.get_fg(x, floor_y + dy) == SiteMat::Air {
                                    self.set_fg(x, floor_y + dy, if cfg.charred && ((x + dy) & 3) == 0 { SiteMat::Charcoal } else { SiteMat::Gravel });
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2. Organic mixed-rock patina (breaks up big uniform brick courses into
        //    natural ancient stone, cobblestone, and weathered slate patches).
        if cfg.wear > 0.0 {
            for ly in 2..self.h - 2 {
                for lx in 2..self.w - 2 {
                    let fg = self.get_fg(lx, ly);
                    if !matches!(fg, SiteMat::Ashlar | SiteMat::CryptStone | SiteMat::CarvedStone | SiteMat::Brick) {
                        continue;
                    }
                    let patch = (hash(&[seed, 0xC1, (lx / 7) as u64, (ly / 5) as u64]) % 1000) as f32 / 1000.0;
                    let fine = (hash(&[seed, 0xC2, (lx / 3) as u64, (ly / 3) as u64]) % 1000) as f32 / 1000.0;
                    if patch < cfg.wear * 0.28 && fine < 0.72 {
                        let repl = if fg == SiteMat::CarvedStone {
                            SiteMat::Stone
                        } else if fine < 0.35 {
                            SiteMat::Stone
                        } else {
                            SiteMat::Cobblestone
                        };
                        self.set_fg(lx, ly, repl);
                    }
                }
            }
        }

        // 3. Organic edge & corner erosion (rounds sharp 90° masonry corners and
        //    adds subtle 1–2 cell hand-chiseled irregularity along exposed stone).
        if cfg.erode > 0.0 {
            let snap = self.fg.clone();
            let (sw, sh) = (self.w, self.h);
            let solid_s = |lx: i32, ly: i32| -> bool {
                if lx >= 0 && lx < sw && ly >= 0 && ly < sh {
                    snap[(ly * sw + lx) as usize].is_solid()
                } else {
                    false
                }
            };
            for ly in 3..sh - 3 {
                for lx in 3..sw - 3 {
                    let fg = snap[(ly * sw + lx) as usize];
                    if !fg.is_masonry() {
                        continue;
                    }
                    // Never erode masonry bordering water/oil basins (keeps cisterns watertight!).
                    if [
                        snap[((ly + 1) * sw + lx) as usize],
                        snap[((ly - 1) * sw + lx) as usize],
                        snap[(ly * sw + lx - 1) as usize],
                        snap[(ly * sw + lx + 1) as usize],
                    ]
                    .iter()
                    .any(|m| matches!(m, SiteMat::Water | SiteMat::Oil))
                    {
                        continue;
                    }
                    let air_n = !solid_s(lx, ly + 1);
                    let air_s = !solid_s(lx, ly - 1);
                    let air_w = !solid_s(lx - 1, ly);
                    let air_e = !solid_s(lx + 1, ly);
                    let open_sides = air_n as u8 + air_s as u8 + air_w as u8 + air_e as u8;
                    let r = (hash(&[seed, 0xE70, lx as u64, ly as u64]) % 1000) as f32 / 1000.0;
                    // Strongly soften sharp 90° convex corners (2+ open sides) and
                    // lightly chip long flat walls so edges feel ancient & organic.
                    if open_sides >= 2 && r < (cfg.erode * 1.65).min(0.85) {
                        self.set_fg(lx, ly, SiteMat::Air);
                    } else if open_sides == 1 && !air_s && r < cfg.erode * 0.22 {
                        let cl = (hash(&[seed, 0xE71, (lx / 4) as u64, (ly / 4) as u64]) % 1000) as f32 / 1000.0;
                        if cl < 0.45 {
                            self.set_fg(lx, ly, SiteMat::Air);
                        }
                    }
                }
            }
        }

        // 4. Overgrowth: moss blankets, hanging moss/glow-vines, grass on sunlit rubble.
        if cfg.moss > 0.0 {
            for lx in 2..self.w - 2 {
                for ly in 2..self.h - 3 {
                    let cur = self.get_fg(lx, ly);
                    if cur != SiteMat::Air && cur != SiteMat::Keep {
                        continue;
                    }
                    let below = self.get_fg(lx, ly - 1);
                    let above = self.get_fg(lx, ly + 1);
                    let h = hash(&[seed, 0xD1, (lx / 3) as u64, (ly / 3) as u64]);
                    let r = (h % 1000) as f32 / 1000.0;

                    if below.is_solid() && !matches!(below, SiteMat::Dirt | SiteMat::Grass) && r < cfg.moss {
                        let thick = if (h >> 12) % 3 == 0 { 2 } else { 1 };
                        for dy in 0..thick {
                            if matches!(self.get_fg(lx, ly + dy), SiteMat::Air | SiteMat::Keep) {
                                self.set_fg(lx, ly + dy, SiteMat::Moss);
                            }
                        }
                        if matches!(below, SiteMat::Gravel | SiteMat::CarvedStone | SiteMat::Stone) && self.get_bg(lx, ly) == SiteMat::Keep && (h >> 18) % 5 == 0 {
                            for dy in 1..=4 {
                                if matches!(self.get_fg(lx, ly + dy), SiteMat::Air | SiteMat::Keep) {
                                    self.set_fg(lx, ly + dy, SiteMat::TallGrass);
                                }
                            }
                        }
                    }

                    if above.is_solid() && self.get_fg(lx, ly - 1) == SiteMat::Air {
                        let vh = hash(&[seed, 0xD2, lx as u64, ly as u64]);
                        if (vh % 1000) as f32 / 1000.0 < cfg.vines {
                            let len = 6 + (vh % 20) as i32;
                            let mat = if cfg.glow_vines && (vh >> 10) % 3 == 0 { SiteMat::GlowVine } else { SiteMat::Moss };
                            for dy in 0..len {
                                if ly - dy > 2 && self.get_fg(lx, ly - dy) == SiteMat::Air {
                                    self.set_fg(lx, ly - dy, mat);
                                } else {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }

        // 5. Cobwebs tucked strictly into true shadowed room upper corners.
        if cfg.webs > 0.0 {
            for ly in 14..self.h - 6 {
                for lx in 6..self.w - 6 {
                    if self.get_fg(lx, ly) != SiteMat::Air || self.get_bg(lx, ly) == SiteMat::Keep {
                        continue;
                    }
                    if !self.get_fg(lx, ly + 1).is_solid() {
                        continue;
                    }
                    for dir in [-1i32, 1] {
                        if !self.get_fg(lx + dir, ly).is_solid() {
                            continue;
                        }
                        let real_wall = (0..6).all(|k| self.get_fg(lx + dir, ly - k).is_solid());
                        let real_ceil = (0..6).all(|k| self.get_fg(lx - dir * k, ly + 1).is_solid());
                        if !real_wall || !real_ceil {
                            continue;
                        }
                        let ch = hash(&[seed, 0xE1, (lx / 14) as u64, (ly / 14) as u64]);
                        if (ch % 1000) as f32 / 1000.0 >= cfg.webs {
                            continue;
                        }
                        let span = 10 + (ch % 8) as i32;
                        for dy in 0..span {
                            for dx in 0..(span - dy) {
                                let wx = lx - dir * dx;
                                let wy = ly - dy;
                                if self.get_fg(wx, wy) == SiteMat::Air && ((wx * 5 + wy * 3) % 4 != 0) {
                                    self.set_fg(wx, wy, SiteMat::Cobweb);
                                }
                            }
                        }
                    }
                }
            }
        }

        // 6. Prune detached masonry crumbs left floating after erosion/collapse.
        let n = (self.w * self.h) as usize;
        let mut grounded = vec![false; n];
        let mut q: Vec<(i32, i32)> = Vec::new();
        for lx in 0..self.w {
            for ly in 0..8.min(self.h) {
                let i = (ly * self.w + lx) as usize;
                if self.fg[i].is_solid() || self.fg[i] == SiteMat::Keep {
                    grounded[i] = true;
                    q.push((lx, ly));
                }
            }
        }
        for ly in 0..self.h {
            for lx in 0..self.w {
                let i = (ly * self.w + lx) as usize;
                if !grounded[i] && self.fg[i] == SiteMat::Keep {
                    grounded[i] = true;
                    q.push((lx, ly));
                }
            }
        }
        while let Some((x, y)) = q.pop() {
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (x + dx, y + dy);
                if let Some(ni) = self.idx(nx, ny)
                    && !grounded[ni]
                    && (self.fg[ni].is_solid() || self.fg[ni] == SiteMat::Platform)
                {
                    grounded[ni] = true;
                    q.push((nx, ny));
                }
            }
        }
        for i in 0..n {
            if self.fg[i].is_solid() && !grounded[i] {
                self.fg[i] = SiteMat::Air;
                if self.bg[i].is_solid() {
                    self.bg[i] = SiteMat::Keep;
                }
            }
        }
    }

    fn finish(self, kind: SiteKind, anchor: (i32, i32), chip: f32, grime: f32) -> Site {
        Site { kind, x0: self.x0, y0: self.y0, w: self.w, h: self.h, anchor, fg: self.fg, bg: self.bg, spawns: self.spawns, markers: self.markers, chip, grime }
    }
}

#[derive(Clone, Copy)]
struct Weather {
    collapse: f32,
    collapse_y0: i32,
    wear: f32,
    erode: f32,
    moss: f32,
    vines: f32,
    glow_vines: bool,
    webs: f32,
    charred: bool,
}

// ---------------------------------------------------------------------------
// 1. Start Valley Sanctuary (Weathered Hearth-Chapel — Organic Dark Slate)
// ---------------------------------------------------------------------------

fn build_sanctuary(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 320;
    let h = 220;
    let ground = surface(cx);
    let y_floor = 60;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    let (nx0, nx1) = (36, 208);
    let (cx0, cx1) = (208, 282);
    let nave_top = y_floor + 104;
    let cloister_top = y_floor + 72;

    c.foundation(nx0 - 12, cx1 + 10, y_floor, SiteMat::CarvedStone, surface);

    // Hidden cellar under the nave (cracked stone hatch in floor).
    c.vaulted_chamber(nx0 + 20, 12, nx1 - 24, y_floor + 2, 7, 14, SiteMat::CryptStone, SiteMat::StoneWall);
    c.rect_fg(nx0 + 78, y_floor - 7, nx0 + 98, y_floor, SiteMat::CrackedStone);
    c.platform(nx0 + 74, nx0 + 102, y_floor - 26);
    c.spawn(nx0 + 48, 20, Spawn::Chest);
    c.spawn(nx0 + 122, 20, Spawn::Prop("candle"));
    c.marker(nx0 + 88, 22, SiteMarkerKind::Lore("sanctuary_cellar"));

    // Main Chapel Nave: weathered ancient carved stone + dark slate roof.
    c.vaulted_chamber(nx0, y_floor - 4, nx1, nave_top, 9, 24, SiteMat::CarvedStone, SiteMat::StoneWall);
    c.buttress(nx0 - 1, y_floor, 86, -1, 14, SiteMat::CarvedStone);
    c.buttress(nx1, y_floor, 86, 1, 12, SiteMat::CarvedStone);
    c.pitched_roof(nx0 - 2, nx1 + 2, nave_top - 4, 50, 10, SiteMat::Slate, SiteMat::StoneWall, SiteMat::Timber);

    c.classical_column(nx0 + 44, y_floor, nave_top - y_floor - 8, 5, None, true, seed ^ 1);
    c.classical_column(nx1 - 44, y_floor, nave_top - y_floor - 8, 5, None, true, seed ^ 2);

    let ncx = (nx0 + nx1) / 2;
    c.rose_window(ncx, y_floor + 74, 21, SiteMat::CarvedStone, SiteMat::RoseGlass);
    c.lancet_window(nx0 + 25, y_floor + 26, 7, 46, SiteMat::CarvedStone, SiteMat::StainedGlass);
    c.lancet_window(nx1 - 25, y_floor + 26, 7, 46, SiteMat::CarvedStone, SiteMat::StainedGlass);

    c.pointed_arch_cut(nx0 + 4, y_floor, 10, 38, 56, SiteMat::Keep);
    c.pointed_arch_cut(nx1 - 4, y_floor, 10, 38, 56, SiteMat::StoneWall);
    c.rect(nx0 - 28, y_floor - 5, nx0, y_floor, SiteMat::Cobblestone, SiteMat::Keep);

    // Timber Smithing Lean-To.
    c.rect(cx0, y_floor, cx1, cloister_top, SiteMat::Air, SiteMat::WoodWall);
    c.rect(cx0, y_floor - 4, cx1, y_floor, SiteMat::Cobblestone, SiteMat::CarvedStone);
    c.rect(cx1 - 7, y_floor, cx1, cloister_top, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.pointed_arch_cut(cx1 - 4, y_floor, 9, 36, 54, SiteMat::Keep);
    c.lancet_window((cx0 + cx1) / 2, y_floor + 22, 10, 36, SiteMat::Timber, SiteMat::LeadedGlass);
    for lx in (cx0 - 2)..=(cx1 + 8) {
        let t = (lx - cx0).max(0) as f32 / (cx1 - cx0 + 8).max(1) as f32;
        let top = cloister_top + 14 - (t * 20.0) as i32;
        for ly in (top - 5)..=top {
            c.set(lx, ly, if ly == top - 5 { SiteMat::Timber } else { SiteMat::Slate }, SiteMat::Slate);
        }
    }

    c.spawn(nx0 - 16, y_floor, Spawn::Station("campfire"));
    c.spawn(ncx, y_floor, Spawn::Station("hearth"));
    c.spawn(nx0 + 52, y_floor, Spawn::Prop("candle"));
    c.spawn(nx1 - 52, y_floor, Spawn::Prop("candle"));
    c.spawn(ncx - 18, y_floor, Spawn::Creature("guide"));
    c.spawn(ncx + 26, y_floor, Spawn::Creature("healer"));
    c.spawn(cx0 + 22, y_floor, Spawn::Station("workbench"));
    c.spawn(cx0 + 46, y_floor, Spawn::Station("furnace"));
    c.spawn(cx0 + 34, y_floor, Spawn::Creature("smith"));
    c.spawn(nx0 + 24, y_floor, Spawn::Creature("merchant"));
    c.marker(ncx, y_floor + 4, SiteMarkerKind::Shrine);
    c.marker(ncx + 12, y_floor + 4, SiteMarkerKind::Lore("sanctuary_hearth"));

    c.weather(seed, Weather { collapse: 0.14, collapse_y0: nave_top - 4, wear: 0.28, erode: 0.32, moss: 0.34, vines: 0.04, glow_vines: false, webs: 0.08, charred: false });
    c.finish(SiteKind::Sanctuary, (cx, ground), 0.12, 0.24)
}

// ---------------------------------------------------------------------------
// 2. The Undertower (Looming Sealed Spire Base — Ancient Monolithic Stone)
// ---------------------------------------------------------------------------

fn build_undertower(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 420;
    let h = 570;
    let ground = surface(cx);
    let y_floor = 64;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    let tcx = w / 2;
    c.foundation(26, w - 26, y_floor, SiteMat::CryptStone, surface);
    c.rect(26, y_floor - 8, w - 26, y_floor, SiteMat::CarvedStone, SiteMat::CryptStone);

    // Asymmetric ruined outer courtyard pillars (one broken short!).
    c.classical_column(46, y_floor, 74, 8, None, false, seed ^ 11);
    c.classical_column(w - 46, y_floor, 74, 8, Some(42), false, seed ^ 12);
    c.fallen_drum(w - 80, y_floor + 6, 14, 7, -0.22);

    // Tier 1 (Base Hall)
    let (b0, b1) = (tcx - 98, tcx + 98);
    let t1_top = y_floor + 154;
    c.vaulted_chamber(b0, y_floor - 4, b1, t1_top, 14, 30, SiteMat::CryptStone, SiteMat::StoneWall);
    c.buttress(b0 - 1, y_floor, 158, -1, 38, SiteMat::CarvedStone);
    c.buttress(b1, y_floor, 158, 1, 38, SiteMat::CarvedStone);

    c.pointed_arch_cut(b0 - 10, y_floor, 26, 40, 58, SiteMat::Keep);
    c.pointed_arch_cut(b1 + 10, y_floor, 26, 40, 58, SiteMat::Keep);
    c.pointed_arch_cut(b0 + 7, y_floor, 14, 42, 60, SiteMat::StoneWall);
    c.pointed_arch_cut(b1 - 7, y_floor, 14, 42, 60, SiteMat::StoneWall);

    // Sealed Obsidian Gatehouse.
    c.pointed_arch_frame(tcx, y_floor, 28, 46, 74, 8, SiteMat::CarvedStone, SiteMat::Obsidian);
    for dx in -24..=24 {
        if let Some(top) = Canvas::arch_y(dx, 24, 44, 68) {
            for dy in 0..top {
                let rune_seam = dx.abs() <= 2 && dy > 16 && dy < 54 && (dy % 6 != 0);
                c.set_fg(tcx + dx, y_floor + dy, if rune_seam { SiteMat::Crystal } else { SiteMat::Obsidian });
            }
        }
    }
    c.rose_window(tcx, y_floor + 112, 22, SiteMat::CarvedStone, SiteMat::RoseGlass);

    // Tier 2 (Mid Spire)
    let (m0, m1) = (tcx - 76, tcx + 76);
    let t2_top = t1_top + 158;
    c.vaulted_chamber(m0, t1_top - 8, m1, t2_top, 12, 24, SiteMat::CryptStone, SiteMat::StoneWall);
    c.buttress(m0 - 1, t1_top - 4, 130, -1, 22, SiteMat::CarvedStone);
    c.buttress(m1, t1_top - 4, 130, 1, 22, SiteMat::CarvedStone);
    c.pointed_arch_cut(m0 + 2, t1_top + 4, 16, 36, 54, SiteMat::Keep);
    c.pointed_arch_cut(m1 - 2, t1_top + 4, 16, 36, 54, SiteMat::Keep);
    c.lancet_window(tcx - 32, t1_top + 28, 8, 74, SiteMat::CarvedStone, SiteMat::StainedGlass);
    c.lancet_window(tcx, t1_top + 36, 10, 84, SiteMat::CarvedStone, SiteMat::RoseGlass);
    c.lancet_window(tcx + 32, t1_top + 28, 8, 74, SiteMat::CarvedStone, SiteMat::StainedGlass);
    c.platform(m0 + 18, m1 - 18, t1_top + 68);

    // Tier 3 (Shattered Asymmetric Crown)
    let (u0, u1) = (tcx - 58, tcx + 58);
    let t3_top = t2_top + 136;
    c.vaulted_chamber(u0, t2_top - 8, u1, t3_top, 10, 18, SiteMat::CryptStone, SiteMat::StoneWall);
    c.battlement(u0 - 6, u1 + 6, t3_top, 9, 7, 14, SiteMat::CarvedStone);
    for (px, ph) in [(u0 + 2, 48), (u1 - 2, 24)] {
        for dy in 0..ph {
            let hw = ((ph - dy) * 7 / ph).max(1);
            for dx in -hw..=hw {
                c.set(px + dx, t3_top + dy, SiteMat::CarvedStone, SiteMat::CarvedStone);
            }
        }
    }
    c.lancet_window(tcx - 20, t2_top + 20, 6, 62, SiteMat::CarvedStone, SiteMat::StainedGlass);
    c.lancet_window(tcx + 20, t2_top + 20, 6, 62, SiteMat::CarvedStone, SiteMat::StainedGlass);
    c.rect_fg(tcx - 16, t2_top - 10, tcx + 16, t2_top + 6, SiteMat::Air);
    c.platform(tcx - 20, tcx + 20, t2_top - 2);
    c.platform(u0 + 16, u1 - 16, t2_top + 54);
    c.rect(b0 - 30, y_floor + 84, b0 - 8, y_floor + 92, SiteMat::CarvedStone, SiteMat::Keep);
    c.rect(b1 + 8, y_floor + 116, b1 + 30, y_floor + 124, SiteMat::CarvedStone, SiteMat::Keep);

    c.spawn(tcx - 62, y_floor, Spawn::Prop("candle"));
    c.spawn(tcx + 62, y_floor, Spawn::Prop("candle"));
    c.spawn(b0 - 46, y_floor, Spawn::Creature("armored_skeleton"));
    c.spawn(b1 + 46, y_floor, Spawn::Creature("skeleton_archer"));
    c.spawn(tcx - 42, y_floor, Spawn::Creature("skeleton"));
    c.spawn(tcx + 42, y_floor, Spawn::Creature("skeleton"));
    c.spawn(tcx, t1_top + 6, Spawn::Creature("chain_wraith"));
    c.spawn(tcx, t2_top + 4, Spawn::Chest);
    c.marker(tcx, y_floor + 8, SiteMarkerKind::SealedGate);
    c.marker(tcx - 36, y_floor + 4, SiteMarkerKind::Lore("undertower_gate"));
    c.marker(tcx, t2_top + 8, SiteMarkerKind::Lore("undertower_crown"));

    c.weather(seed, Weather { collapse: 0.34, collapse_y0: t3_top - 24, wear: 0.35, erode: 0.42, moss: 0.30, vines: 0.05, glow_vines: false, webs: 0.22, charred: true });
    c.finish(SiteKind::Undertower, (cx, ground), 0.16, 0.28)
}

// ---------------------------------------------------------------------------
// 3. FLAGSHIP MEGA-DUNGEON: THE SPRAWLING HAUNTED MANOR (2,560 × 1,280 cells!)
//    Elden Ring / BG3 / Spencer Mansion scale:
//    - Foreboding Outer Courtyard with towering bg Gate Arch, 3 unnerving
//      weathered statues you walk right past (Weeping Veil, Faceless Watcher,
//      Broken Winged Angel), leaning gravestones, and Courtyard Well shortcut.
//    - Dark, opaque, asymmetrical Surface Manor (12+ furnished abandoned rooms
//      with real wooden doors, paintings, banners, tables, chairs, beds,
//      bookcases, barrels, crates, dusty attics, crooked Bell Spire).
//    - Real walkable enclosed Cellar Stairwell descending into a VAST, DARK,
//      WEAVING 4-STRATUM SUBTERRANEAN LABYRINTH (Wine Cellars, Guard Barracks,
//      Weaving Catacomb Maze & Torture Oubliettes, Grand Flooded Cisterns,
//      Cave-Breached Ossuary with Elden Ring well shortcut, and a colossal
//      800×192 Dread Cathedral built over ancient fluted Númenórean columns).
//    - 100% enterable & fully navigable without mining (verified by unit test!).
// ---------------------------------------------------------------------------

fn build_haunted_mansion(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 2560;
    let h = 1536;
    let ground = surface(cx);
    // Align origin to exact 8-cell BLOCK grid so every `wooden_door` works with
    // `world.door_at` & `auto_doors` 100% reliably!
    let y_g = 1024; // 128 blocks underground for 4 crypt strata + Deep Abandoned Mine + 64 blocks above!
    let x0 = ((cx - w / 2) / 8) * 8;
    let y0 = ((ground - y_g) / 8) * 8;
    let mut c = Canvas::new(x0, y0, w, h);

    // Surface horizontal zones — "Compression & Release" Spencer Mansion / Castlevania layout:
    //   Outer West Courtyard:              0 ..  544  (gate arch, iron fence, dead trees, 3 pixel-art statues!)
    //   West Gatehouse & Crooked Spire:  544 ..  696  (tight shadowed entry + soaring bell spire)
    //   West Portrait Hall + Parlors:    696 .. 1080  (branching low hallways + partitioned dark rooms!)
    //   RELEASE 1 — Grand Dark Foyer:   1080 .. 1296  (soaring double-height chandelier hall + sweeping stair)
    //   Butler's Compression Passage:   1296 .. 1448  (tight dark link hallway + locked servant room above!)
    //   RELEASE 2 — Grand Banquet Hall: 1448 .. 1784  (colossal fluted-column banquet hall + 2-story library!)
    //   Servants' Wing + Cellar Stair:  1784 .. 2016  (tight pantry corridor + enclosed descent into labyrinth!)
    //   RELEASE 3 — East Conservatory:  2016 .. 2256  (broken stained-glass ribs open to sky, east exit)
    //   East Ruined Terrace:            2256 .. 2560
    let (sp0, sp1) = (544, 696);
    let (co0, co1) = (696, 1080);
    let (fo0, fo1) = (1080, 1296);
    let (bu0, bu1) = (1296, 1448);
    let (ba0, ba1) = (1448, 1784);
    let (sv0, sv1) = (1784, 2016);
    let (cn0, cn1) = (2016, 2256);

    // Solid foundation under the entire surface manor & courtyard + deep stone
    // encasing all 4 subterranean labyrinth strata!
    c.foundation(40, 2320, y_g, SiteMat::CryptStone, surface);
    c.rect(144, 24, 2416, y_g - 2, SiteMat::Stone, SiteMat::Stone);

    // =========================================================================
    // FORE-COURTYARD WITH UNNERVING STATUES (0..544 — ZERO BLOCKING BUMPS!)
    // =========================================================================
    // Clear BOTH foreground AND background sky above courtyard & east terrace so
    // natural dirt/rock hillsides never show behind the gothic gate & statues!
    c.rect(0, y_g, sp0, y_g + 240, SiteMat::Air, SiteMat::Air);
    c.rect(cn1, y_g, w, y_g + 220, SiteMat::Air, SiteMat::Air);
    c.rect(40, y_g - 8, sp0 + 8, y_g, SiteMat::Cobblestone, SiteMat::CryptStone);
    // Smooth walkable stone approach steps on the far west & east so rolling hills
    // NEVER create an unclimbable cliff in front of the entrance!
    for side in [-1i32, 1] {
        let edge = if side < 0 { 40 } else { 2256 };
        let g_here = (surface(x0 + edge) - y0).clamp(y_g - 96, y_g + 96);
        if g_here < y_g - 4 {
            let ramp_len = ((y_g - g_here) * 2).min(180);
            for step in 0..ramp_len {
                let lx = edge + side * step;
                let ry = y_g - (step / 2);
                for ly in (ry - 10).max(8)..ry {
                    c.set_fg(lx, ly, SiteMat::Cobblestone);
                }
                for ly in ry..(ry + 120).min(h) {
                    c.set(lx, ly, SiteMat::Air, SiteMat::Air);
                }
            }
        } else if g_here > y_g + 4 {
            // Cut a smooth sloped path down from a higher hillside into the courtyard!
            let ramp_len = ((g_here - y_g) * 2).min(180);
            for step in 0..ramp_len {
                let lx = edge + side * step;
                let ry = y_g + (step / 2);
                for ly in ry..(ry + 120).min(h) {
                    c.set(lx, ly, SiteMat::Air, SiteMat::Air);
                }
            }
        }
    }
    // Low crumbling mossy parapet & wrought-iron fence spanning the dead estate grounds (bg).
    c.courtyard_fence(144, sp0, y_g, seed ^ 0x10);
    // Two gnarled leafless twisted dead trees framing the gate & courtyard statues (bg).
    c.dead_tree(162, y_g, 118, 1, seed ^ 0x14);
    c.dead_tree(412, y_g, 104, -1, seed ^ 0x15);
    // Towering Gothic Gate Arch (weathered CryptStone + wrought-iron portcullis teeth in bg!).
    c.courtyard_gate(108, y_g);
    // Three Unnerving 3D-Sculpted Statues lining the dead courtyard (all bg!).
    c.eerie_statue(224, y_g, 0, seed ^ 0x11); // Weeping Veil
    c.eerie_statue(352, y_g, 1, seed ^ 0x12); // Faceless Hooded Watcher
    c.eerie_statue(476, y_g, 2, seed ^ 0x13); // Broken Winged Angel / Gargoyle
    // Tilted mossy gravestones in bg along the courtyard verge.
    for (gx, gh, gt) in [(184, 22, -2), (258, 26, 3), (394, 20, -3), (434, 24, 2)] {
        c.gravestone(gx, y_g, gh, gt);
    }
    c.spawn(144, y_g, Spawn::Prop("candle")); // lone eerie flame at the outer gate
    c.spawn(504, y_g, Spawn::Prop("candle")); // dim candle flickering by the Manor front door

    // Abandoned Courtyard Well (x: 280..312): vertical Elden Ring shortcut rising
    // all the way up from Stratum 4's Deep Ossuary!
    let well_cx = 296;
    let s1_y = 856;
    let s2_y = 656;
    let s3_y = 456;
    let s4_y = 256;
    let s5_y = 48; // Stratum 5: THE DEEP ABANDONED MINE!
    c.rect(well_cx - 24, s4_y, well_cx + 24, y_g, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(well_cx - 16, well_cx + 16, s4_y + 8, y_g - 8, 0, SiteMat::StoneWall);
    c.rect_fg(well_cx - 16, y_g - 8, well_cx + 16, y_g, SiteMat::CrackedStone);
    // Weathered CryptStone well rim + timber posts + peaked slate canopy over open sky.
    c.rect_bg(well_cx - 20, y_g, well_cx + 20, y_g + 12, SiteMat::CryptStone);
    c.rect_bg(well_cx - 22, y_g + 12, well_cx + 22, y_g + 15, SiteMat::SculptedStone);
    c.rect_bg(well_cx - 16, y_g + 15, well_cx - 13, y_g + 44, SiteMat::Timber);
    c.rect_bg(well_cx + 13, y_g + 15, well_cx + 16, y_g + 44, SiteMat::Timber);
    for dy in 0..11 {
        let hw = 23 - dy * 2;
        for dx in -hw..=hw {
            c.set_bg(well_cx + dx, y_g + 42 + dy, SiteMat::Slate);
        }
    }

    // =========================================================================
    // SUBTERRANEAN LABYRINTH — 5 VAST WEAVING STRATA (y: 48 .. 1024!)
    //   Stratum 1 (Wine Cellars, Barracks, Alchemy):    y = 856 .. 1016
    //   Stratum 2 (2-Tier Branching Catacomb Maze):     y = 656 ..  840
    //   Stratum 3 (Flooded Cisterns & Drowned Hall):    y = 456 ..  640
    //   Stratum 4 (Deep Ossuary & Dread Cathedral):     y = 256 ..  440
    //   Stratum 5 (DEEP ABANDONED MINE → Caverns!):     y =  48 ..  240
    // =========================================================================

    // --- STRATUM 1: WINE CELLARS, GUARD BARRACKS, PRISON CORRIDOR & ALCHEMY ---
    // 1A. West Prison Cell Wing (544..1040) — dark corridor + 3 barred/doored cells!
    c.vaulted_chamber(544, s1_y - 8, 1048, y_g, 8, 14, SiteMat::CryptStone, SiteMat::StoneWall);
    // Partition into dark holding cells with wooden doors!
    c.rect(720, s1_y, 728, y_g - 8, SiteMat::CryptStone, SiteMat::StoneWall);
    c.rect(888, s1_y, 896, y_g - 8, SiteMat::CryptStone, SiteMat::StoneWall);
    c.wooden_door(720, s1_y, SiteMat::StoneWall);
    c.wooden_door(888, s1_y, SiteMat::StoneWall);
    c.spawn(610, s1_y, Spawn::Station("bed"));
    c.spawn(790, s1_y, Spawn::Station("bed"));
    c.spawn(660, s1_y, Spawn::Chest);
    c.spawn(830, s1_y, Spawn::Creature("skeleton"));
    c.spawn(960, s1_y, Spawn::Creature("zombie"));
    c.marker(630, s1_y + 4, SiteMarkerKind::Lore("manor_prison"));

    // 1B. Long Weaving Guard Corridor (1040..1624, low eerie ceiling 72 tall!)
    c.vaulted_chamber(1040, s1_y - 8, 1632, s1_y + 84, 8, 12, SiteMat::CryptStone, SiteMat::StoneWall);
    c.wooden_door(1040, s1_y, SiteMat::StoneWall);
    for nx in [1120, 1220, 1320, 1420, 1520] {
        c.bg_niche(nx, s1_y + 6, 12, 46, SiteMat::CryptStone, SiteMat::Basalt);
    }
    c.spawn(1160, s1_y + 24, Spawn::Station("banner_red"));
    c.spawn(1360, s1_y + 24, Spawn::Station("banner_red"));
    c.spawn(1240, s1_y, Spawn::Creature("armored_skeleton"));
    c.spawn(1460, s1_y, Spawn::Creature("skeleton_archer"));
    c.spawn(1300, s1_y, Spawn::Station("barrel"));
    c.spawn(1322, s1_y, Spawn::Station("crate"));

    // 1C. Grand Wine Vaults & Cellar Landing (1624..2024) — connects from Servants' Wing above!
    c.vaulted_chamber(1624, s1_y - 8, 2024, y_g, 8, 20, SiteMat::CryptStone, SiteMat::StoneWall);
    c.wooden_door(1624, s1_y, SiteMat::StoneWall);
    // Rows of wine barrels, crates, table & oil slick!
    for bx in [1676, 1698, 1720, 1796, 1818] {
        c.spawn(bx, s1_y, Spawn::Station("barrel"));
    }
    c.spawn(1752, s1_y, Spawn::Station("crate"));
    c.spawn(1856, s1_y, Spawn::Station("table"));
    for lx in 1730..1788 {
        for ly in s1_y..(s1_y + 4) {
            c.set_fg(lx, ly, SiteMat::Oil);
        }
    }
    c.spawn(1896, s1_y, Spawn::Creature("zombie"));
    c.spawn(1764, s1_y, Spawn::Creature("rat_lithe"));
    c.spawn(1940, s1_y, Spawn::Prop("candle")); // lone flickering cellar candle

    // 1D. East Dark Alchemy & Storage Wing (2016..2344) — branches east with a 2nd stairwell down!
    c.vaulted_chamber(2016, s1_y - 8, 2344, y_g - 16, 8, 16, SiteMat::CryptStone, SiteMat::WoodWall);
    c.wooden_door(2016, s1_y, SiteMat::StoneWall);
    c.spawn(2072, s1_y, Spawn::Station("bookcase"));
    c.spawn(2116, s1_y, Spawn::Station("table"));
    c.spawn(2154, s1_y, Spawn::Station("chair"));
    c.spawn(2204, s1_y, Spawn::Station("bookcase"));
    c.spawn(2136, s1_y + 30, Spawn::Station("wall_shelf"));
    c.spawn(2180, s1_y, Spawn::Creature("zombie_warlock"));
    c.spawn(2292, s1_y, Spawn::Chest);

    // --- STRATUM 2: 2-TIER BRANCHING CATACOMB MAZE & TORTURE OUBLIETTES ---
    // Lower tier (`s2_y = 656..740`) + Upper tier (`s2_hi = 744..840`) woven
    // together with branching T-junction corridors, dead-end reliquaries & stairwells!
    let s2_hi = s2_y + 88;
    // 2A. West Catacomb Gallery + Upper Reliquary Alcove (360..928)
    c.vaulted_chamber(360, s2_y - 8, 928, s2_hi - 4, 8, 12, SiteMat::CryptStone, SiteMat::StoneWall);
    c.vaulted_chamber(360, s2_hi - 8, 928, s1_y - 16, 8, 12, SiteMat::CryptStone, SiteMat::StoneWall);
    // Partition upper west catacomb into branching dead-end tomb + passage!
    c.rect(584, s2_hi, 592, s1_y - 16, SiteMat::CryptStone, SiteMat::StoneWall);
    c.wooden_door(584, s2_hi, SiteMat::StoneWall);
    c.stair_shaft(632, 696, s2_hi, s1_y, SiteMat::StoneWall);
    c.stair_shaft(768, 832, s2_y, s2_hi, SiteMat::StoneWall);
    c.stair_shaft(416, 480, s2_y, s2_hi, SiteMat::StoneWall);
    c.eerie_statue(512, s2_y, 0, seed ^ 0x21);
    c.spawn(412, s2_hi, Spawn::Chest);
    c.spawn(460, s2_hi, Spawn::Creature("skeleton_mage"));
    c.spawn(740, s2_y, Spawn::Creature("armored_skeleton"));
    c.spawn(660, s2_y, Spawn::Station("crate"));

    // 2B. Central Torture Oubliette & Spike Pit (920..1464) — grand vertical pit between maze wings!
    c.vaulted_chamber(920, s2_y - 8, 1464, s1_y - 16, 8, 22, SiteMat::CryptStone, SiteMat::StoneWall);
    c.wooden_door(920, s2_y, SiteMat::StoneWall);
    c.wooden_door(920, s2_hi, SiteMat::StoneWall);
    c.platform(928, 1020, s2_hi);
    for lx in 1040..1320 {
        if (lx % 6) < 4 {
            c.set_fg(lx, s2_y, SiteMat::Spikes);
            if (lx % 6) == 1 || (lx % 6) == 2 {
                c.set_fg(lx, s2_y + 1, SiteMat::Spikes);
                c.set_fg(lx, s2_y + 2, SiteMat::Spikes);
            }
        }
    }
    // Overhead catwalk & platforms safely spanning the spike pit!
    c.platform(1010, 1130, s2_y + 34);
    c.platform(1160, 1280, s2_y + 42);
    c.platform(1290, 1365, s2_y + 34);
    c.platform(1360, 1456, s2_hi);
    c.spawn(1180, s2_y + 46, Spawn::Creature("chain_wraith"));
    c.spawn(1390, s2_y, Spawn::Creature("skeleton_archer"));
    c.spawn(976, s2_y + 26, Spawn::Station("banner_red"));

    // 2C. East Winding Bone Maze & Branching Reliquary (1456..1920) — 2 looping corridors with doors!
    c.vaulted_chamber(1456, s2_y - 8, 1920, s2_hi - 4, 8, 12, SiteMat::CryptStone, SiteMat::StoneWall);
    c.wooden_door(1456, s2_y, SiteMat::StoneWall);
    c.vaulted_chamber(1456, s2_hi - 8, 1920, s1_y - 16, 8, 12, SiteMat::CryptStone, SiteMat::StoneWall);
    c.wooden_door(1456, s2_hi, SiteMat::StoneWall);
    // Mid-corridor partition creating a real branching room with dead-end treasure!
    c.rect(1688, s2_y, 1696, s2_hi - 8, SiteMat::CryptStone, SiteMat::StoneWall);
    c.wooden_door(1688, s2_y, SiteMat::StoneWall);
    c.stair_shaft(1520, 1584, s2_y, s2_hi, SiteMat::StoneWall);
    c.stair_shaft(1824, 1888, s2_y, s2_hi, SiteMat::StoneWall);
    c.spawn(1680, s2_hi + 4, Spawn::Chest);
    c.spawn(1730, s2_hi + 4, Spawn::Creature("necromancer"));
    c.spawn(1640, s2_y, Spawn::Creature("zombie_crimson"));

    // 2D. Far-East Crypt Vestibule (1912..2312) — connected from East Alchemy Wing above!
    c.vaulted_chamber(1912, s2_y - 8, 2312, s1_y - 16, 8, 18, SiteMat::CryptStone, SiteMat::StoneWall);
    c.wooden_door(1912, s2_y, SiteMat::StoneWall);
    c.wooden_door(1912, s2_hi, SiteMat::StoneWall);
    c.platform(1920, 2000, s2_hi);
    c.stair_shaft(2200, 2264, s2_y, s1_y, SiteMat::StoneWall);
    c.eerie_statue(2060, s2_y, 1, seed ^ 0x22);
    c.spawn(2000, s2_y, Spawn::Creature("armored_skeleton"));
    c.spawn(2140, s2_y, Spawn::Chest);

    // --- STRATUM 3: FLOODED UNDERCROFT & DROWNED CISTERNS (y = 248..408) ---
    // 3A. West Drowned Corridor (360..896) — linked from West Catacombs above!
    c.vaulted_chamber(360, s3_y - 8, 904, s2_y - 16, 8, 18, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft(496, 560, s3_y, s2_y, SiteMat::StoneWall);
    c.spawn(660, s3_y, Spawn::Creature("zombie"));
    c.spawn(770, s3_y, Spawn::Creature("rat_lithe"));

    // 3B. Grand Flooded Cistern Hall (896..1696 — 800 wide × 152 tall!)
    c.vaulted_chamber(896, s3_y - 8, 1704, s2_y - 16, 10, 26, SiteMat::CryptStone, SiteMat::StoneWall);
    c.wooden_door(896, s3_y + 40, SiteMat::StoneWall);
    c.rect(860, s3_y, 908, s3_y + 40, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_run(796, s3_y, 868, s3_y + 40, SiteMat::CryptStone);
    for px in [990, 1110, 1230, 1350, 1470, 1590] {
        c.classical_column(px, s3_y, 146, 7, None, true, seed ^ px as u64);
    }
    // Dark waist-deep cistern water strictly below the +40 doorway sills,
    // held inside a watertight stone basin + rotten elevated catwalks!
    let cis_w = s3_y + 34;
    c.rect_fg(896, s3_y - 10, 1704, s3_y, SiteMat::Stone);
    c.rect_fg(896, s3_y, 908, s3_y + 40, SiteMat::Stone);
    c.rect_fg(1692, s3_y, 1704, s3_y + 40, SiteMat::Stone);
    for ly in s3_y..cis_w {
        for lx in 908..1692 {
            if c.get_fg(lx, ly) == SiteMat::Air {
                c.set_fg(lx, ly, SiteMat::Water);
            }
        }
    }
    c.platform(912, 1080, cis_w + 14);
    c.platform(1110, 1290, cis_w + 22);
    c.platform(1320, 1500, cis_w + 16);
    c.platform(1530, 1692, cis_w + 14);
    c.rect_fg(1272, s3_y - 8, 1304, s3_y + 2, SiteMat::CrackedStone); // drain plug!
    c.spawn(1050, s3_y + 6, Spawn::Creature("drowned"));
    c.spawn(1380, s3_y + 6, Spawn::Creature("drowned"));
    c.spawn(1510, s3_y + 14, Spawn::Creature("cave_eel"));
    c.spawn(1280, s3_y + 4, Spawn::Chest);

    // 3C. East Cave-Breached Aqueduct (1696..2264) — natural rock smashing in!
    c.vaulted_chamber(1696, s3_y - 8, 2264, s2_y - 16, 10, 20, SiteMat::CryptStone, SiteMat::StoneWall);
    c.wooden_door(1696, s3_y + 40, SiteMat::StoneWall);
    c.rect(1692, s3_y, 1744, s3_y + 40, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_run(1740, s3_y + 40, 1812, s3_y, SiteMat::CryptStone);
    c.stair_shaft(2128, 2192, s3_y, s2_y, SiteMat::StoneWall);
    c.cave_intrusion(seed ^ 0xA1, 1890, s2_y - 26, 52, 22, SiteMat::Stone);
    c.cave_intrusion(seed ^ 0xA2, 2020, s2_y - 20, 44, 22, SiteMat::Dirt);
    c.spawn(1860, s3_y, Spawn::Creature("zombie_crimson"));

    // --- STRATUM 4: DEEP OSSUARY & COLOSSAL DREAD CATHEDRAL (y = 56..232) ---
    // 4A. Deep Cave-Breached Ossuary (312..976) — loops straight to Courtyard Well shortcut!
    c.vaulted_chamber(312, s4_y - 8, 984, s3_y - 16, 10, 22, SiteMat::CryptStone, SiteMat::StoneWall);
    // Connect Courtyard Well Shaft (well_cx = 296) behind a breakable shortcut wall!
    c.rect(well_cx + 12, s4_y, 326, s4_y + 56, SiteMat::Air, SiteMat::StoneWall);
    c.rect_fg(308, s4_y, 324, s4_y + 56, SiteMat::CrackedStone);
    // Stair-shaft down from Stratum 3 West Drowned Corridor into Deep Ossuary!
    c.stair_shaft(400, 464, s4_y, s3_y, SiteMat::StoneWall);
    c.cave_intrusion(seed ^ 0xB1, 610, s3_y - 24, 50, 24, SiteMat::Stone);
    c.cave_intrusion(seed ^ 0xB2, 790, s3_y - 22, 46, 22, SiteMat::Stone);
    c.eerie_statue(550, s4_y, 0, seed ^ 0x31);
    c.eerie_statue(730, s4_y, 2, seed ^ 0x32);
    c.spawn(640, s4_y, Spawn::Creature("necromancer"));
    c.spawn(840, s4_y, Spawn::Creature("zombie_crimson"));
    c.spawn(360, s4_y, Spawn::Chest);
    c.marker(650, s4_y + 8, SiteMarkerKind::Lore("manor_deep_ossuary"));

    // 4B. COLOSSAL GREAT DREAD CATHEDRAL — BOSS SANCTUM (976..1840, 864 × 184!)
    //     Built atop towering ancient fluted Númenórean columns!
    c.vaulted_chamber(976, s4_y - 12, 1840, s3_y - 8, 12, 36, SiteMat::CryptStone, SiteMat::StoneWall);
    c.wooden_door(976, s4_y, SiteMat::StoneWall);
    // Also reachable from East Aqueduct above via an eastern grand descent shaft!
    c.stair_shaft(1744, 1808, s4_y, s3_y, SiteMat::StoneWall);
    for px in [1090, 1200, 1310, 1420, 1530, 1640] {
        c.classical_column(px, s4_y, s3_y - s4_y - 20, 9, None, true, seed ^ px as u64);
    }
    // Spacious elevated combat ledges for dodging, pogoing & grappling!
    c.platform(1080, 1240, s4_y + 68);
    c.platform(1460, 1620, s4_y + 68);
    c.platform(1260, 1440, s4_y + 116);
    // Ancient stepped altar dais at the heart of the boss cathedral.
    c.rect(1280, s4_y, 1440, s4_y + 8, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.rect(1312, s4_y + 8, 1408, s4_y + 14, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.spawn(1140, s4_y + 28, Spawn::Station("banner_red"));
    c.spawn(1560, s4_y + 28, Spawn::Station("banner_red"));
    c.spawn(1268, s4_y, Spawn::Station("candelabra")); // two lonely lights framing the boss dais
    c.spawn(1452, s4_y, Spawn::Station("candelabra"));
    c.spawn(1360, s4_y + 16, Spawn::Creature("dread_knight"));
    c.spawn(1392, s4_y + 14, Spawn::Chest);
    c.marker(1360, s4_y + 20, SiteMarkerKind::Lore("manor_dread_cathedral"));

    // Secret ancient reliquary hidden behind `FalseWall` on the far east wall!
    c.vaulted_chamber(1832, s4_y - 8, 1984, s4_y + 88, 8, 14, SiteMat::CryptStone, SiteMat::StoneWall);
    c.rect_fg(1828, s4_y, 1844, s4_y + 56, SiteMat::FalseWall);
    c.spawn(1896, s4_y, Spawn::Chest);
    c.spawn(1932, s4_y, Spawn::Chest);

    // =========================================================================
    // STRATUM 5 — THE DEEP ABANDONED MINE UNDERNEATH THE CRYPT (y = 48 .. 232!)
    //   Where the Manor's ancient lords dug too deep beneath the Dread Cathedral:
    //   rough-hewn Stone/Basalt tunnels shored up with rotting Timber frames,
    //   branching ore galleries, collapsed timber chutes, and a deep cavern breach!
    // =========================================================================
    let m_hi = s5_y + 92; // Upper mine gallery tier (140)
    // 5A. West Timber-Shored Ore Seam & Dead-End Rich Alcove (384..1000)
    c.vaulted_chamber(384, s5_y - 8, 1000, m_hi - 4, 8, 16, SiteMat::Stone, SiteMat::Basalt);
    c.vaulted_chamber(384, m_hi - 8, 824, s4_y - 16, 8, 14, SiteMat::Stone, SiteMat::Basalt);
    // Breached shaft descending from Stratum 4 Deep Ossuary into the Deep Mine!
    c.stair_shaft(520, 584, m_hi, s4_y, SiteMat::WoodWall);
    c.stair_shaft(704, 768, s5_y, m_hi, SiteMat::WoodWall);
    c.shoring(&[424, 520, 618, 716, 810, 944], s5_y, m_hi - 12);
    c.shoring(&[422, 510, 620, 706, 784], m_hi, s4_y - 24);
    c.spawn(508, m_hi - 14, Spawn::Hanging(HangingKind::Lantern, 25));
    c.cave_intrusion(seed ^ 0xD1, 460, m_hi - 10, 38, 16, SiteMat::Stone);
    c.cave_intrusion(seed ^ 0xD2, 870, m_hi - 10, 42, 18, SiteMat::Basalt);
    c.spawn(436, s5_y, Spawn::Chest);
    c.spawn(474, s5_y, Spawn::Station("ore_cart"));
    c.spawn(608, s5_y, Spawn::Station("crate"));
    c.spawn(840, s5_y, Spawn::Creature("zombie_crimson"));

    // 5B. Central Grand Collapsed Mine Haulage Hall (992..1688) — multi-level timber scaffold!
    c.vaulted_chamber(992, s5_y - 8, 1696, s4_y - 16, 10, 26, SiteMat::Stone, SiteMat::Basalt);
    c.wooden_door(992, s5_y, SiteMat::WoodWall);
    // A flooded winding shaft divides the loading floor. Step across
    // the broken staging or climb the hoist to the strongbox above.
    let floor = s5_y + 2;
    c.rect(1232, 18, 1376, floor, SiteMat::Stone, SiteMat::Basalt);
    c.rect(1240, 26, 1368, floor, SiteMat::Water, SiteMat::Basalt);
    c.rect_fg(1240, floor - 3, 1368, floor, SiteMat::Air);
    c.rock_cut(seed ^ 0xA17, 1304, 139, 184, 92);
    c.shoring(&[1032, 1120, 1224], floor, 114);
    c.shoring(&[1384, 1504, 1624], floor, 114);
    c.shoring(&[1120, 1224, 1384, 1504], 114, 172);
    c.shoring(&[1032, 1120, 1224, 1384, 1504, 1624], 172, 230);
    for x in [1032, 1624] {
        c.rect_bg(x - 4, 114, x + 4, 172, SiteMat::Timber);
    }
    c.platform(1024, 1248, 114);
    c.platform(1360, 1632, 114);
    c.platform(1112, 1512, 172);
    c.platform(1056, 1104, 80);
    c.platform(1544, 1592, 80);
    c.platform(1136, 1184, 144);
    c.platform(1432, 1480, 144);
    c.platform(1280, 1328, 64);
    c.cave_intrusion(seed ^ 0xD3, 1144, 232, 54, 22, SiteMat::Stone);
    c.cave_intrusion(seed ^ 0xD4, 1510, 236, 48, 20, SiteMat::Basalt);
    c.spawn(1050, floor, Spawn::Station("barrel"));
    c.spawn(1110, floor, Spawn::Station("crate"));
    c.spawn(1190, floor, Spawn::Station("ore_cart"));
    c.spawn(1170, 112, Spawn::Hanging(HangingKind::Lantern, 23));
    c.spawn(1304, 170, Spawn::Hanging(HangingKind::ClimbChain, 96));
    c.spawn(1352, 170, Spawn::Hanging(HangingKind::Lantern, 79));
    c.spawn(1468, 118, Spawn::Station("crate"));
    c.spawn(1250, 176, Spawn::Chest);
    // One sentry in the far bay. A player on the chain needs room
    // to read the landing before a fight, especially in the dark.
    c.spawn(1596, floor, Spawn::Creature("armored_skeleton"));
    c.marker(1320, s5_y + 8, SiteMarkerKind::Lore("manor_deep_mine"));

    // 5C. East Deep Shaft & Breached Cavern Drop (1688..2160) — links up to Cathedral & down to Caverns!
    c.vaulted_chamber(1688, s5_y - 8, 2160, s4_y - 16, 10, 22, SiteMat::Stone, SiteMat::Basalt);
    c.wooden_door(1688, s5_y, SiteMat::WoodWall);
    // Second vertical mine shaft connecting East Cathedral / Aqueduct down into East Mine!
    c.stair_shaft(1744, 1808, s5_y, s4_y, SiteMat::WoodWall);
    c.rock_cut(seed ^ 0xA18, 2016, 132, 115, 92);
    c.shoring(&[1832, 1936, 2088], floor, 230);
    c.spawn(1960, 221, Spawn::Hanging(HangingKind::Lantern, 122));
    c.spawn(2016, 221, Spawn::Hanging(HangingKind::ClimbChain, 181));
    c.spawn(1880, floor, Spawn::Station("ore_cart"));
    // Natural broken floor chute at bottom of the East Mine opening downward into the world's caverns!
    c.rect(1984, 0, 2048, s5_y + 4, SiteMat::Air, SiteMat::Keep);
    c.platform(1980, 2052, s5_y - 2);
    c.spawn(2108, floor, Spawn::Station("barrel"));
    c.spawn(2080, s5_y, Spawn::Chest);

    // =========================================================================
    // SURFACE MANOR — "COMPRESSION & RELEASE" ARCHITECTURE (y_g = 1024 .. 1536)
    //   Claustrophobic dark portrait hallways & split stairwells connecting
    //   dramatic grand setpiece halls (Foyer, Banquet, Two-Story Library, Conservatory)!
    // =========================================================================
    let f2_y = y_g + 168; // 1192 (multiple of 8!)
    let f3_y = f2_y + 120; // 1312 (multiple of 8!)

    // 5A. West Gatehouse & Soaring Crooked Bell-Spire (544..696, rising to y = 1432!)
    let spire_top = y_g + 408;
    c.vaulted_chamber(sp0, y_g - 8, sp1, spire_top, 10, 20, SiteMat::CryptStone, SiteMat::StoneWall);
    c.pitched_roof(sp0 - 2, sp1 + 2, spire_top - 6, 84, 5, SiteMat::Slate, SiteMat::StoneWall, SiteMat::Timber);
    c.wooden_door(sp0, y_g, SiteMat::Keep);
    for (i, ly) in (y_g + 40..spire_top - 40).step_by(40).enumerate() {
        if i % 2 == 0 {
            c.platform(sp0 + 12, (sp0 + sp1) / 2 + 16, ly);
        } else {
            c.platform((sp0 + sp1) / 2 - 16, sp1 - 12, ly);
        }
    }
    c.lancet_window((sp0 + sp1) / 2, y_g + 120, 4, 42, SiteMat::CarvedStone, SiteMat::LeadedGlass);
    c.lancet_window((sp0 + sp1) / 2, y_g + 240, 5, 48, SiteMat::CarvedStone, SiteMat::LeadedGlass);
    c.lancet_window((sp0 + sp1) / 2, y_g + 332, 6, 44, SiteMat::CarvedStone, SiteMat::RoseGlass);
    c.spawn(sp0 + 44, y_g + 26, Spawn::Station("moth_banner"));
    c.spawn(sp0 + 88, y_g + 26, Spawn::Station("lady_portrait"));
    c.spawn(sp0 + 116, y_g + 2, Spawn::Station("candelabra"));
    c.spawn((sp0 + sp1) / 2, y_g + 250, Spawn::Creature("chain_wraith"));
    c.spawn((sp0 + sp1) / 2, spire_top - 30, Spawn::Chest);
    c.marker(sp0 + 72, y_g + 4, SiteMarkerKind::Lore("manor_vestibule"));

    // 5B. COMPRESSION — Claustrophobic West Portrait Hallway (696..1080, low 76-tall!)
    //     + Two partitioned dark parlors/studies directly overhead with branching stairwells!
    let corr_top = y_g + 80;
    c.vaulted_chamber(co0 - 4, y_g - 8, co1 + 4, corr_top, 8, 10, SiteMat::CryptStone, SiteMat::WoodWall);
    c.wooden_door(co0, y_g, SiteMat::WoodWall);
    // A long, quiet sightline from the gate. The repeated face is
    // defaced only at the far end, just before the foyer.
    let west_study = hash(&[seed, 0xA21]) & 1 == 0;
    c.wainscot(704, 1076, y_g);
    c.reeded_column(882, y_g, 70, 5);
    c.arcade(716, 882, y_g + 44, 20);
    c.arcade(882, 1060, y_g + 44, 20);
    c.lancet_window(786, y_g + 20, 7, 42, SiteMat::Timber, SiteMat::DiamondPane);
    c.spawn(756, y_g + 24, Spawn::Station("lady_portrait"));
    c.spawn(824, y_g + 22, Spawn::Station("moth_banner"));
    c.spawn(942, y_g + 24, Spawn::Station("slashed_portrait"));
    c.spawn(910, y_g + 26, Spawn::Station("wall_shelf"));
    c.spawn(796, y_g, Spawn::Station("velvet_chair"));
    c.spawn(974, y_g, Spawn::Station("vigil_table"));
    c.spawn(1020, y_g, Spawn::Creature("rat_lithe"));

    // Two Partitioned Dark Parlors directly above West Corridor (corr_top..f2_y)
    c.vaulted_chamber(co0 - 4, corr_top - 4, co1 + 4, f2_y, 8, 12, SiteMat::CryptStone, SiteMat::DuskPlaster);
    c.rect(880, corr_top, 888, f2_y - 4, SiteMat::CryptStone, SiteMat::DuskPlaster);
    c.wooden_door(880, corr_top, SiteMat::DuskPlaster);
    let parlor_step = if west_study { 996 } else { 708 };
    c.stair_shaft(parlor_step, parlor_step + 56, y_g, corr_top + 4, SiteMat::Keep);
    c.lancet_window(806, corr_top + 24, 7, 44, SiteMat::Timber, SiteMat::DiamondPane);
    c.spawn(756, corr_top + 4, Spawn::Station("folio_case"));
    c.spawn(808, corr_top + 4, Spawn::Station("oak_table"));
    c.spawn(844, corr_top + 4, Spawn::Station("velvet_chair"));
    c.spawn(932, corr_top + 26, Spawn::Station("lady_portrait"));
    c.spawn(732, corr_top + 4, Spawn::Chest);
    if west_study {
        c.spawn(920, corr_top + 4, Spawn::Creature("zombie"));
    }

    // 5C. Foyer shell. The stair hall continues through the bedroom wing.
    c.vaulted_chamber(fo0 - 4, y_g - 8, fo1 + 4, f2_y + 4, 8, 28, SiteMat::CryptStone, SiteMat::KeepWall);
    c.wooden_door(fo0, y_g, SiteMat::KeepWall);
    // Cut the open stair hall after the upstairs slab is in place.

    // 5D. COMPRESSION — Butler's Dark Passage & Trophy Alcove (1296..1448, low 80-tall link!)
    c.vaulted_chamber(bu0 - 4, y_g - 8, bu1 + 4, corr_top, 8, 10, SiteMat::CryptStone, SiteMat::WoodWall);
    c.wooden_door(bu0, y_g, SiteMat::WoodWall);
    c.spawn(bu0 + 56, y_g + 24, Spawn::Station("lady_portrait"));
    c.spawn(bu0 + 96, y_g, Spawn::Station("barrel"));
    c.spawn(bu0 + 118, y_g, Spawn::Station("crate"));
    c.spawn(bu0 + 76, y_g, Spawn::Creature("skeleton"));
    // The servants’ mezzanine has a second flight in the east plan.
    c.vaulted_chamber(bu0 - 4, corr_top - 4, bu1 + 4, f2_y, 8, 12, SiteMat::CryptStone, SiteMat::KeepWall);
    c.stair_shaft(bu0 + 48, bu0 + 104, y_g, corr_top + 4, SiteMat::WoodWall);
    c.spawn(bu0 + 36, corr_top + 4, Spawn::Chest);
    c.lancet_window(bu0 + 112, corr_top + 16, 6, 48, SiteMat::Timber, SiteMat::DiamondPane);

    // 5E. RELEASE 2 — Colossal Abandoned Dining / Banquet Hall (1448..1784 — 336 × 168!)
    c.vaulted_chamber(ba0 - 4, y_g - 8, ba1 + 4, f2_y + 4, 8, 30, SiteMat::CryptStone, SiteMat::DuskPlaster);
    c.wooden_door(ba0, y_g, SiteMat::DuskPlaster);
    c.supper_room(seed, y_g);
    // One clear duel or a pair of guards. No wraith through the library floor.
    c.spawn(1716, y_g, Spawn::Creature("armored_skeleton"));
    if !west_study {
        c.spawn(1492, y_g + 75, Spawn::Creature("skeleton_archer"));
    }

    // 5F. COMPRESSION — Servants' Pantry & ENCLOSED BASEMENT STAIRWELL (1784..2016)!
    c.vaulted_chamber(sv0 - 4, y_g - 8, sv1 + 4, y_g + 104, 8, 12, SiteMat::CryptStone, SiteMat::WoodWall);
    c.wooden_door(sv0, y_g, SiteMat::WoodWall);
    c.spawn(1824, y_g, Spawn::Station("barrel"));
    c.spawn(1850, y_g, Spawn::Station("crate"));
    c.spawn(1882, y_g, Spawn::Station("oak_table"));
    c.spawn(1848, y_g + 36, Spawn::Station("wall_shelf"));
    // WIDE, CLEAR, GUARANTEED-WALKABLE STAIR-SHAFT DESCENDING TO STRATUM 1 WINE CELLARS!
    c.stair_shaft(1904, 1984, s1_y, y_g, SiteMat::KeepWall);
    // Leave the pantry landing safe to inspect before the descent.

    // 5G. RELEASE 3 — Half-Collapsed East Conservatory / Garden Exit (2016..2256)
    c.vaulted_chamber(cn0 - 4, y_g - 8, cn1, y_g + 144, 8, 28, SiteMat::CarvedStone, SiteMat::KeepWall);
    c.wooden_door(cn0, y_g, SiteMat::KeepWall);
    c.wooden_door(cn1 - 8, y_g, SiteMat::Keep);
    c.lancet_window(2090, y_g + 22, 11, 74, SiteMat::CarvedStone, SiteMat::MoonGlass);
    c.lancet_window(2172, y_g + 22, 11, 74, SiteMat::CarvedStone, SiteMat::DiamondPane);
    for lx in 2064i32..2208 {
        let d = ((lx - 2136).abs() as f32 / 72.0).min(1.0);
        let drop = (48.0 * (1.0 - d * d)) as i32;
        for ly in (y_g + 144 - drop)..(y_g + 152) {
            c.set(lx, ly, SiteMat::Air, SiteMat::Keep);
        }
    }
    c.spawn(2072, y_g, Spawn::Station("potted_plant"));
    c.spawn(2186, y_g, Spawn::Station("potted_plant"));
    c.spawn(2136, y_g, Spawn::Chest);
    c.spawn(2180, y_g, Spawn::Creature("zombie_crimson"));

    // =========================================================================
    // SURFACE MANOR — FLOOR 2: BRANCHING BEDCHAMBERS, TWO-STORY LIBRARY & ATTICS
    // =========================================================================
    // 6A. Bedchamber Wing & Portrait Corridor (696..1448, f2_y..f3_y)
    c.vaulted_chamber(co0 - 4, f2_y - 8, bu1 + 4, f3_y, 8, 16, SiteMat::CryptStone, SiteMat::DuskPlaster);
    c.wooden_door(co0, f2_y, SiteMat::DuskPlaster);
    // The west route climbs from the study into a single long suite.
    // The east route instead links the servants' mezzanine to the library.
    let partition = 864;
    if !west_study {
        c.rect(partition, f2_y, partition + 8, f3_y - 8, SiteMat::CryptStone, SiteMat::DuskPlaster);
        c.wooden_door(partition, f2_y, SiteMat::DuskPlaster);
    }
    let stair = if west_study { 816 } else { 1320 };
    c.stair_shaft(stair, stair + 48, corr_top + 4, f2_y, SiteMat::Keep);
    c.rect(1032, f2_y, 1040, f3_y - 8, SiteMat::CryptStone, SiteMat::DuskPlaster);
    c.rect(1288, f2_y, 1296, f3_y - 8, SiteMat::CryptStone, SiteMat::DuskPlaster);
    c.wooden_door(1032, f2_y, SiteMat::DuskPlaster);
    c.wooden_door(1288, f2_y, SiteMat::DuskPlaster);
    for (west, east) in [(704, partition), (partition + 8, 1032), (1040, 1288), (1296, 1444)] {
        c.wainscot(west, east, f2_y);
    }
    c.lancet_window(814, f2_y + 28, 8, 62, SiteMat::Timber, SiteMat::DiamondPane);
    c.lancet_window(902, f2_y + 32, 6, 54, SiteMat::Timber, SiteMat::DiamondPane);
    c.stair_hall(y_g, west_study);
    c.spawn(752, f2_y, Spawn::Station("bed"));
    c.spawn(808, f2_y, Spawn::Station("oak_table"));
    c.spawn(838, f2_y, Spawn::Station("velvet_chair"));
    c.spawn(780, f2_y + 28, Spawn::Station("lady_portrait"));
    c.spawn(790, f2_y, Spawn::Creature(if west_study { "chain_wraith" } else { "zombie_crimson" }));
    // East bedroom
    c.spawn(924, f2_y, Spawn::Station(if west_study { "vigil_table" } else { "bed" }));
    c.spawn(998, f2_y, Spawn::Station("folio_case"));
    c.spawn(940, f2_y + 48, Spawn::Station("lady_portrait"));
    c.spawn(956, f2_y, Spawn::Chest);
    // East Gallery Vestibule (1296..1448) — tight darkened anteroom before the Library!
    c.spawn(1348, f2_y + 26, Spawn::Station("moth_banner"));
    c.spawn(1396, f2_y + 28, Spawn::Station("lady_portrait"));
    // A pause at the library door, whichever stair the player took.

    // 6B. Two-Story Abandoned Library (1448..1784, f2_y..f2_y+152!)
    let lib_top = f2_y + 152;
    c.vaulted_chamber(ba0 - 4, f2_y - 8, ba1 + 4, lib_top, 8, 22, SiteMat::CryptStone, SiteMat::WoodWall);
    c.wooden_door(ba0, f2_y, SiteMat::WoodWall);
    c.reading_room(seed, f2_y);
    c.spawn(1724, f2_y, Spawn::Creature(if west_study { "necromancer" } else { "skeleton_mage" }));
    c.marker(1640, f2_y + 8, SiteMarkerKind::Lore("manor_library"));

    // Secret Study hidden behind `FalseAshlar` wall east of the Library!
    c.vaulted_chamber(sv0 - 4, y_g + 100, sv1 + 4, f3_y, 8, 16, SiteMat::CryptStone, SiteMat::WoodWall);
    c.rect_fg(ba1 - 6, f2_y, ba1 + 8, f2_y + 56, SiteMat::FalseAshlar);
    c.lancet_window((sv0 + sv1) / 2, y_g + 142, 7, 56, SiteMat::CarvedStone, SiteMat::DiamondPane);
    if !west_study {
        // A crawl through the pantry ceiling behind the cellar stairs.
        c.stair_shaft(1936, 1984, y_g, y_g + 108, SiteMat::Keep);
        c.rect_fg(1936, y_g + 96, 1984, y_g + 104, SiteMat::FalseAshlar);
    }
    c.spawn(sv0 + 52, y_g + 108, Spawn::Station("folio_case"));
    c.spawn(sv0 + 96, y_g + 108, Spawn::Station("oak_table"));
    c.spawn(sv0 + 136, y_g + 108, Spawn::Chest);
    c.spawn(sv0 + 208, y_g + 108, Spawn::Prop("candle"));
    c.marker(sv0 + 96, y_g + 114, SiteMarkerKind::Lore("manor_secret_study"));

    // 6C. Steep Brooding Dark-Slate Gothic Roofs, Roosting Bat Attics & Chimneys!
    c.rect(780, f3_y - 8, 798, f3_y + 108, SiteMat::Brick, SiteMat::Brick);
    c.rect(1690, lib_top - 8, 1708, lib_top + 118, SiteMat::Brick, SiteMat::Brick);

    // West Bedchamber dark-slate pitched roof + bat-roosting attic swarm!
    c.pitched_roof(co0 - 6, bu1 + 6, f3_y - 6, 102, 12, SiteMat::Slate, SiteMat::WoodWall, SiteMat::Timber);
    for lx in (co0 + 40)..(bu1 - 40) {
        let ceil = Canvas::roof_underside(co0 - 6, bu1 + 6, f3_y - 6, 102, 12, lx);
        for ly in f3_y..ceil {
            c.set(lx, ly, SiteMat::Air, SiteMat::WoodWall);
        }
    }
    c.rect_fg(832, f3_y - 6, 1224, f3_y, SiteMat::Planks);
    c.stair_shaft_with_headroom(1056, 1112, f2_y, f3_y, 26, SiteMat::WoodWall);
    c.spawn(920, f3_y, Spawn::Station("crate"));
    c.spawn(944, f3_y, Spawn::Station("barrel"));
    for bx in [980, 1152] {
        c.spawn(bx, f3_y + 38, Spawn::Creature("vampire_bat"));
    }
    c.spawn(880, f3_y, Spawn::Chest);

    // Tall Library dark-slate pitched roof rising asymmetrically higher!
    c.pitched_roof(ba0 - 8, ba1 + 8, lib_top - 6, 112, 12, SiteMat::Slate, SiteMat::WoodWall, SiteMat::Timber);
    for lx in (ba0 + 44)..(ba1 - 44) {
        let ceil = Canvas::roof_underside(ba0 - 8, ba1 + 8, lib_top - 6, 112, 12, lx);
        for ly in lib_top..ceil {
            c.set(lx, ly, SiteMat::Air, SiteMat::WoodWall);
        }
    }
    c.rect_fg(1496, lib_top - 6, 1736, lib_top, SiteMat::Planks);
    c.stair_shaft_with_headroom(1584, 1640, f2_y + 66, lib_top, 26, SiteMat::Keep);
    c.spawn(1530, lib_top, Spawn::Station("crate"));
    c.spawn(1690, lib_top + 38, Spawn::Creature("vampire_bat"));
    c.spawn(1710, lib_top, Spawn::Chest);

    // Servants' wing dark-slate pitched roof.
    c.pitched_roof(sv0 - 4, sv1 + 6, f3_y - 6, 68, 10, SiteMat::Slate, SiteMat::WoodWall, SiteMat::Timber);

    // Organic weathering (roof collapse kept high on attics so floors/doors stay intact!).
    c.weather(seed, Weather { collapse: 0.16, collapse_y0: f3_y + 30, wear: 0.36, erode: 0.32, moss: 0.34, vines: 0.05, glow_vines: false, webs: 0.34, charred: false });
    c.finish(SiteKind::HauntedMansion, (cx, ground), 0.16, 0.30)
}

// ---------------------------------------------------------------------------
// 3b. The Grand Ruined Citadel (3,840×2,400 Colossal 4-Tier Vertical Fortress)
//     A Stormveil / Castlevania / Elden Ring hillside mega-castle soaring +1,344
//     cells into the sky and plunging -960 cells deep underground:
//     - 4 Ascending Hillside Tiers: West Gatehouse (1024) → Lower Bailey &
//       Ruined Chapel (1088) → Vaulted Great Hall (1152) → Labyrinthine Inner
//       Keep & Clock Spire (1216) → East Ruined Cloister (1152 → 1088)
//     - 4 Towering Spires & Towers:
//       1. West Rampart Watchtower (rising to 1600, 4 floors + ballista roof)
//       2. Ruined Chapel Bell-Lantern Spire (rising to 1768)
//       3. Colossal Clock & Sovereign Bell Spire (rising to 2368 — 7 vertical
//          levels, giant Rose Clockface, bronze gears, exterior watch balconies,
//          500-cell climbable spine chain, & triple-arched Belfry Crown!)
//       4. Detached Ruined Astronomer's Tower (rising to 1848) linked by a
//          dramatic broken Flying Bridge (1520) over the East Cloister!
//     - 4 Playable Aerial Sky-Bridges & Rooftop Infiltration Routes (1312, 1480,
//       1520, 1648) including curved Great Hall skylight drops onto high rafters
//       above a pair of cuttable chandeliers.
//     - Interior routes:
//       * Above ground: the upper crossing, partition walls, back stairs and
//         high windows follow the choice of council hall or apothecary.
//         The library connects both variants to the clock spire.
//       * Below ground: 3-tier 12-room Winding Bone & Catacomb Labyrinth
//     - 552-Cell Abyssal Hanging Oubliette Pit (4 stacked barred cell tiers,
//       5 cuttable Hanging Iron Cages, 500-cell ClimbChain) → Flooded Grand
//       Cistern → Colossal Lord Commander's Cathedral Tomb (Fallen Templar) &
//       Two-Tier Royal Reliquary Vault!
// ---------------------------------------------------------------------------

fn build_ruined_citadel(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 3840;
    let h = 2400;
    let ground = surface(cx);

    // 4 ascending hillside elevation tiers (all block-aligned multiples of 8!).
    let y1 = 1024; // Tier 1: West Siege Causeway & Tower #1 Gatehouse Base
    let y2 = 1088; // Tier 2 (+64): Lower Bailey Courtyard, Ruined Chapel & Far-East Cloister
    let y3 = 1152; // Tier 3 (+128): Soaring Vaulted Great Hall & East Astronomer Courtyard
    let y4 = 1216; // Tier 4 (+192): Labyrinthine Inner Keep Ground & Colossal Clock Spire Base

    // Upper tower, sky-bridge & attic elevations.
    let y_wt2 = 1168; // Tower #1 Floor 2: Arrow Gallery
    let y_via = 1312; // Tower #1 Floor 3, Mid Viaduct Sky-Bridge & Chapel Organ Loft
    let y_wt_top = 1448; // Tower #1 Siege Battlement Roof
    let y_sky = 1480; // High Rampart Sky-Bridge & Chapel Rooftop Walk
    let y_ch_sp = 1616; // Tower #2 Chapel Bell-Lantern Spire Chamber (peaking at 1768!)
    let y_gh2 = 1360; // Great Hall Choir Galleries & Inner Keep Maze Floor 2
    let y_rafter = 1512; // Playable Great Hall High Timber Rafters under skylight breaches!
    let y_gh_eave = 1568; // Great Hall Slate Roof Eave (peak 1720)
    let y_ek3 = 1504; // Inner Keep Maze Floor 3: Lord's Bedchamber, Attic Maze & Upper Library
    let y_ek_top = 1648; // Inner Keep Battlement Roof & Aerial Bridge to Clock Spire
    let y_sp2 = 1368; // Clock Spire Level 2: Pendulum Gallery
    let y_sp3 = 1520; // Clock Spire Level 3: Lower Gearworks & Flying Bridge to Astronomer's Tower!
    let y_sp4 = 1672; // Clock Spire Level 4: Grand Rose Clockface Mechanism Chamber (208 tall!)
    let y_sp5 = 1880; // Clock Spire Level 5: High Crenellated Watch-Parapet & Exterior Balconies
    let y_sp6 = 2040; // Clock Spire Level 6: Open Triple-Arched Sovereign Belfry Crown (peak 2368!)

    // Subterranean Under-Citadel strata (nearly 1,000 cells deep!).
    let s1_y = 856; // Stratum 1: Upper Oubliette, Dungeon Guardroom & Inner Keep Undercroft
    let s1_e = 888; // Stratum 1 Raised Center: Smugglers' Wine & Provision Vaults
    let oub_t2 = 720; // Oubliette Tier 2 Cells
    let oub_t3 = 584; // Oubliette Tier 3 Cells
    let s2_top = 688; // Catacomb Labyrinth Upper Tier
    let s2_mid = 568; // Catacomb Labyrinth Mid Tier
    let s2_bot = 448; // Oubliette Abyssal Floor (552 deep!), Grand Flooded Cistern & Catacomb Bottom
    let s3_w = 144; // West Ceremonial Hall of Kings (stepping down 144 → 104 → 64)
    let s3_y = 64; // Colossal Lord Commander's Cathedral Tomb (Fallen Templar) & Lower Reliquary
    let s3_hi = 192; // East Upper Reliquary Gallery

    let x0 = ((cx - w / 2) / 8) * 8;
    let y0 = ((ground - y1) / 8) * 8;
    let mut c = Canvas::new(x0, y0, w, h);

    // Horizontal architectural zones (all multiples of 8!).
    let (ba0, ba1) = (368, 624); // Tower #1: West Gatehouse & Rampart Watchtower
    let (cy0, cy1) = (624, 1040); // Tier 2: Sweeping Ramp, Lower Bailey & Twin Sky-Bridges
    let (ch0, ch1) = (1040, 1360); // Tier 2: Ruined Castle Chapel + Tower #2 Spire (1120..1280)
    let (gh0, gh1) = (1360, 2048); // Tier 3: Soaring Vaulted Great Hall + Rooftop Rafters
    let (ek0, ek1) = (2048, 2784); // Tier 4: 4-Story Labyrinthine Inner Keep!
    let (sp0, sp1) = (2784, 3072); // Tower #3: Colossal Clock & Sovereign Bell Spire (rising to 2368!)
    let (at0, at1) = (3232, 3456); // Tower #4: Detached Ruined Astronomer's Tower (rising to 1848!)
    let (cl0, cl1) = (3456, 3760); // East Stepped Descent & Ruined Cloister

    // Monumental 4-tier terrain-hugging Ashlar stone foundation plinths!
    c.foundation(40, ba1 + 16, y1, SiteMat::Ashlar, surface);
    c.foundation(ba1, ch1 + 16, y2, SiteMat::Ashlar, surface);
    c.foundation(ch1, gh1 + 16, y3, SiteMat::Ashlar, surface);
    c.foundation(gh1, sp1 + 16, y4, SiteMat::Ashlar, surface);
    c.foundation(sp1, at1 + 16, y3, SiteMat::Ashlar, surface);
    c.foundation(at1, cl1 + 8, y2, SiteMat::Ashlar, surface);

    // Clear open sky above every stepped terrace & tower crown so hills never clip!
    c.rect(0, y1, ba0, h, SiteMat::Air, SiteMat::Air);
    c.rect(ba0 - 24, y_wt_top, ba1 + 16, h, SiteMat::Air, SiteMat::Air);
    c.rect(cy0, y1, 720, h, SiteMat::Air, SiteMat::Air);
    c.rect(720, y2, cy1, h, SiteMat::Air, SiteMat::Air);
    c.rect(ch0, y_sky, ch1, h, SiteMat::Air, SiteMat::Air);
    c.rect(gh0, y_gh_eave, gh1, h, SiteMat::Air, SiteMat::Air);
    c.rect(ek0, y_ek_top, ek1, h, SiteMat::Air, SiteMat::Air);
    c.rect(sp1, y3, at0, h, SiteMat::Air, SiteMat::Air);
    c.rect(at0, 1672, at1, h, SiteMat::Air, SiteMat::Air);
    c.rect(cl0, y2, w, h, SiteMat::Air, SiteMat::Air);

    // =========================================================================
    // 1. TIER 1 (`y1 = 1024`): WEST SIEGE CAUSEWAY & TOWER #1 WATCHTOWER (0..624)
    // =========================================================================
    c.rect(40, y1 - 8, ba0 + 8, y1, SiteMat::Cobblestone, SiteMat::Ashlar);
    // Smooth sloped cobblestone approaches at West (`y1 = 1024`) and East (`y2 = 1088`) flanks!
    for (side, edge, floor_y) in [(-1i32, 40i32, y1), (1, cl1, y2)] {
        let g_here = (surface(x0 + edge) - y0).clamp(floor_y - 160, floor_y + 160);
        if g_here < floor_y - 4 {
            let ramp_len = ((floor_y - g_here) * 2).min(240);
            for step in 0..ramp_len {
                let lx = edge + side * step;
                let ry = floor_y - (step / 2);
                for ly in (ry - 10).max(8)..ry {
                    c.set_fg(lx, ly, SiteMat::Cobblestone);
                }
                for ly in ry..(ry + 180).min(h) {
                    c.set(lx, ly, SiteMat::Air, SiteMat::Air);
                }
            }
        } else if g_here > floor_y + 4 {
            let ramp_len = ((g_here - floor_y) * 2).min(240);
            for step in 0..ramp_len {
                let lx = edge + side * step;
                let ry = floor_y + (step / 2);
                for ly in ry..(ry + 180).min(h) {
                    c.set(lx, ly, SiteMat::Air, SiteMat::Air);
                }
            }
        }
    }
    c.citadel_arcade_arch(144, y1, 44, 68, 96, 16, y1 + 118, SiteMat::Ashlar, SiteMat::SculptedStone);
    c.classical_column(244, y1, 96, 7, Some(58), true, seed ^ 0xA1);
    c.eerie_statue(304, y1, 2, seed ^ 0xA2);
    c.gravestone(196, y1, 22, -2);
    c.spawn(176, y1, Spawn::Station("barrel"));
    c.spawn(200, y1, Spawn::Station("crate"));
    c.spawn(268, y1, Spawn::Station("stone_urn"));
    c.spawn(316, y1, Spawn::Station("brazier"));
    c.spawn(252, y1, Spawn::Creature("skeleton"));

    // TOWER #1: West Gatehouse & 4-Story Rampart Watchtower (`368..624`, rising to `1600`!).
    c.buttress(ba0 - 2, y1, 340, -1, 20, SiteMat::Ashlar);
    c.rect(ba0, y1, ba1, y_wt_top, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(ba0 + 16, y1, ba1 - 8, y_wt2 - 12, SiteMat::Air, SiteMat::StoneWall);
    c.rect(ba0 + 12, y_wt2, ba1 - 12, y_via - 12, SiteMat::Air, SiteMat::StoneWall);
    c.rect(ba0 + 12, y_via, ba1 - 12, y_wt_top - 10, SiteMat::Air, SiteMat::WoodWall);

    // Portcullis archway + Ground Guardroom (`y1 = 1024`).
    c.pointed_arch_cut(ba0 + 24, y1, 24, 56, 78, SiteMat::StoneWall);
    for dx in (-18..=18).step_by(6) {
        for dy in 1..=14 {
            c.set_bg(ba0 + 24 + dx, y1 + 76 - dy, SiteMat::Basalt);
        }
    }
    c.citadel_door(416, y1, SiteMat::StoneWall);
    c.citadel_door(ba1 - 8, y1, SiteMat::StoneWall);
    c.bg_niche(528, y1 + 16, 16, 52, SiteMat::SculptedStone, SiteMat::CryptStone);
    c.spawn(480, y1, Spawn::Station("armor_stand"));
    c.spawn(556, y1, Spawn::Station("weapon_rack"));
    c.spawn(592, y1, Spawn::Station("barrel"));
    c.spawn(520, y1 + 40, Spawn::Station("royal_standard"));
    c.spawn(520, y_wt2 - 14, Spawn::Hanging(HangingKind::Lantern, 42));
    c.spawn(516, y1, Spawn::Creature("armored_skeleton"));

    // Floor 2 (`1168`): Murder-Hole Arrow Gallery + Floor 3 (`1312`): Watch Captain's Chamber!
    for (fy, bg) in [(y_wt2, SiteMat::StoneWall), (y_via, SiteMat::WoodWall)] {
        c.lancet_window(ba0 + 54, fy + 24, 7, 52, SiteMat::SculptedStone, SiteMat::LeadedGlass);
        c.lancet_window(ba1 - 54, fy + 24, 7, 52, SiteMat::SculptedStone, SiteMat::LeadedGlass);
        let _ = bg;
    }
    c.stair_shaft(436, 492, y1, y_wt2, SiteMat::StoneWall);
    c.stair_shaft(528, 584, y_wt2, y_via, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(448, 504, y_via, y_wt_top, 36, SiteMat::Keep);
    c.citadel_door(ba1 - 8, y_via, SiteMat::WoodWall); // Opens East onto Mid Viaduct Sky-Bridge!
    c.spawn(480, y_wt2, Spawn::Station("weapon_rack"));
    c.spawn(404, y_wt2, Spawn::Station("crate"));
    c.spawn(456, y_wt2, Spawn::Creature("skeleton_archer"));
    c.spawn(540, y_via, Spawn::Station("war_table"));
    c.spawn(584, y_via, Spawn::Station("brazier"));
    c.spawn(532, y_wt_top - 12, Spawn::Hanging(HangingKind::Lantern, 36));
    c.spawn(544, y_via, Spawn::Creature("armored_skeleton"));

    // Tower #1 Roof (`y_wt_top = 1448`): West Turret Cap (`368..452`, peak `1600`) + Open Ballista Battlement!
    c.rect(ba0, y_wt_top, ba0 + 84, y_wt_top + 64, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(ba0 + 10, y_wt_top, ba0 + 74, y_wt_top + 54, SiteMat::Air, SiteMat::Air);
    c.citadel_arcade_arch(ba0 + 42, y_wt_top, 20, 30, 44, 10, y_wt_top + 64, SiteMat::Ashlar, SiteMat::SculptedStone);
    c.pitched_roof(ba0 - 4, ba0 + 88, y_wt_top + 64, 88, 8, SiteMat::Slate, SiteMat::StoneWall, SiteMat::Timber);
    c.corbeled_battlement(ba0 + 84, ba1 + 4, y_wt_top, 10, 8, 14, SiteMat::Ashlar, seed ^ 0xB1);
    for lx in (ba0 + 84)..(ba1 - 4) {
        let off = (lx - ba0).rem_euclid(18);
        let bh = if off < 10 { 14 } else { 7 };
        for dy in 0..bh {
            c.set_bg(lx, y_wt_top + dy, SiteMat::Ashlar);
        }
    }
    c.rect_fg(448, y_wt_top - 10, 504, y_wt_top + 48, SiteMat::Air);
    c.platform(448, 504, y_wt_top - 4);
    c.spawn(ba0 + 42, y_wt_top, Spawn::Chest);
    // Keep the parapet behind the siege equipment, with solid merlons at the ends.
    c.rect_fg(504, y_wt_top, 604, y_wt_top + 14, SiteMat::Air);
    c.spawn(ba0 + 164, y_wt_top, Spawn::Station("ballista"));
    c.spawn(ba1 - 36, y_wt_top, Spawn::Station("brazier"));
    c.spawn(ba0 + 180, y_wt_top, Spawn::Creature("skeleton_archer"));

    // =========================================================================
    // 2. TIER 2 (`y2 = 1088`): LOWER BAILEY & TWIN STACKED SKY-BRIDGES (624..1040)
    // =========================================================================
    c.rect(624, y1 - 12, 648, y1, SiteMat::Cobblestone, SiteMat::Ashlar);
    for step in 0..8 {
        let sx0 = 648 + step * 9;
        let sx1 = sx0 + 9;
        let sy = y1 + (step + 1) * 8;
        c.rect(sx0, y1 - 12, sx1, sy, SiteMat::Ashlar, SiteMat::Ashlar);
        c.rect_fg(sx0, sy - 4, sx1, sy, SiteMat::Cobblestone);
    }
    c.rect(720, y1 - 8, cy1 + 8, y2 - 8, SiteMat::Ashlar, SiteMat::Ashlar);
    c.rect(720, y2 - 8, cy1 + 8, y2, SiteMat::Cobblestone, SiteMat::Ashlar);

    // SKY-BRIDGE #1 (Mid Viaduct Walk at `y_via = 1312` — 224 cells above Lower Bailey!).
    for ax in [692, 832, 972] {
        c.citadel_arcade_arch(ax, y2, 58, 128, 188, 20, y_via - 12, SiteMat::Ashlar, SiteMat::SculptedStone);
    }
    c.corbeled_battlement(cy0, 810, y_via, 12, 8, 14, SiteMat::Ashlar, seed ^ 0xC1);
    c.corbeled_battlement(858, cy1, y_via, 12, 8, 14, SiteMat::Ashlar, seed ^ 0xC2);
    c.rect_fg(cy0, y_via, cy1, y_via + 68, SiteMat::Air);
    for lx in cy0..cy1 {
        if (810..858).contains(&lx) {
            continue;
        }
        let off = (lx - cy0).rem_euclid(20);
        let bh = if off < 12 { 14 } else { 7 };
        for dy in 0..bh {
            c.set_bg(lx, y_via + dy, SiteMat::Ashlar);
        }
    }
    c.platform(806, 862, y_via - 4);
    c.spawn(748, y_via - 12, Spawn::Hanging(HangingKind::Chain, 74));
    c.spawn(912, y_via - 12, Spawn::Hanging(HangingKind::Cage, 86));
    c.spawn(728, y_via, Spawn::Station("brazier"));
    c.spawn(948, y_via, Spawn::Station("armor_stand"));
    c.spawn(776, y_via, Spawn::Creature("skeleton_archer"));

    // SKY-BRIDGE #2 (High Rampart Sky-Walk at `y_sky = 1480` — 168 cells ABOVE Mid Viaduct!).
    // Stepped flying parapet climbs 32 cells (`1448 → 1480`) from Tower #1 Roof!
    for step in 0..4 {
        let sx0 = ba1 + step * 8;
        let sy = y_wt_top + (step + 1) * 8;
        c.rect(sx0, sy - 10, sx0 + 10, sy, SiteMat::Ashlar, SiteMat::Ashlar);
    }
    for ax in [712, 836, 960] {
        c.citadel_arcade_arch(ax, y_via, 48, 86, 134, 16, y_sky - 10, SiteMat::Ashlar, SiteMat::SculptedStone);
    }
    c.corbeled_battlement(656, 780, y_sky, 10, 8, 12, SiteMat::Ashlar, seed ^ 0xC5);
    c.corbeled_battlement(828, cy1, y_sky, 10, 8, 12, SiteMat::Ashlar, seed ^ 0xC6);
    c.rect_fg(656, y_sky, cy1, y_sky + 68, SiteMat::Air);
    for lx in 656..cy1 {
        if (780..828).contains(&lx) {
            continue;
        }
        let off = (lx - 656).rem_euclid(18);
        let bh = if off < 10 { 14 } else { 7 };
        for dy in 0..bh {
            c.set_bg(lx, y_sky + dy, SiteMat::Ashlar);
        }
    }
    c.platform(776, 832, y_sky - 4);
    c.spawn(740, y_sky - 10, Spawn::Hanging(HangingKind::Cage, 68));
    c.spawn(896, y_sky - 10, Spawn::Hanging(HangingKind::Lantern, 46));
    c.spawn(716, y_sky, Spawn::Station("ballista"));
    c.spawn(944, y_sky, Spawn::Station("brazier"));
    c.spawn(896, y_sky, Spawn::Creature("skeleton_archer"));

    // Lower Bailey Courtyard ground features (`y2 = 1088`).
    c.dead_tree(760, y2, 124, 1, seed ^ 0xC3);
    c.eerie_statue(816, y2, 0, seed ^ 0xC4);
    // Ruined Castle Forge lean-to (`860..992`).
    for lx in 860..992 {
        let roof_y = y2 + 66 - ((lx - 860) / 10);
        for dy in 0..5 {
            c.set_bg(lx, roof_y + dy, SiteMat::Timber);
        }
    }
    for px in [864, 984] {
        for ly in y2..(y2 + 64) {
            c.set_bg(px, ly, SiteMat::Timber);
            c.set_bg(px + 1, ly, SiteMat::Timber);
        }
    }
    c.spawn(884, y2, Spawn::Station("furnace"));
    c.spawn(924, y2, Spawn::Station("anvil"));
    c.spawn(962, y2, Spawn::Station("workbench"));
    c.spawn(790, y2, Spawn::Station("stone_urn"));
    c.spawn(1010, y2, Spawn::Station("crate"));
    c.spawn(968, y2, Spawn::Creature("armored_skeleton"));

    // =========================================================================
    // 3. TIER 2 (`y2 = 1088`): RUINED CASTLE CHAPEL & TOWER #2 SPIRE (1040..1360)
    // =========================================================================
    c.rect(ch0, y2, ch1, y_sky, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(ch0 + 12, y2, ch1 - 10, y_sky - 12, SiteMat::Air, SiteMat::StoneWall);
    // Upper Organ Loft Gallery (`y_via = 1312`, spanning West half `1052..1156` clear of Rose Window!) + ladder!
    c.rect(ch0 + 12, y_via - 8, 1156, y_via, SiteMat::Ashlar, SiteMat::Ashlar);
    c.stair_shaft(1060, 1116, y2, y_via, SiteMat::StoneWall);
    c.citadel_door(ch0, y2, SiteMat::StoneWall);
    c.citadel_door(ch0, y_via, SiteMat::StoneWall);
    // Crenellated Chapel Rooftop (`y_sky = 1480`) flanking Tower #2 Spire!
    for lx in ch0..ch1 {
        let off = (lx - ch0).rem_euclid(20);
        let bh = if off < 12 { 14 } else { 7 };
        for dy in 0..bh {
            c.set_bg(lx, y_sky + dy, SiteMat::Ashlar);
        }
    }
    // Chapel Interior (`bg` shattered Pipe Organ, giant Rose Window & stained lancets).
    c.pipe_organ_bg(ch0 + 174, y2 + 6, 42, 168, seed ^ 0xC4A9);
    c.rosette(ch0 + 174, y2 + 236, 36);
    c.lancet_window(ch0 + 52, y2 + 40, 8, 76, SiteMat::SculptedStone, SiteMat::DiamondPane);
    c.lancet_window(ch1 - 52, y2 + 88, 9, 86, SiteMat::SculptedStone, SiteMat::DiamondPane);
    // Grand Chancel Stair climbing +64 UP (`1088 → 1152`) into Tier 3 Great Hall!
    for step in 0..8 {
        let sx0 = 1280 + step * 8;
        let sy = y2 + (step + 1) * 8;
        c.rect(sx0, y2, sx0 + 8, sy, SiteMat::CarvedStone, SiteMat::CarvedStone);
    }
    c.rect(1344, y2, ch1, y3, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.spawn(ch0 + 62, y2, Spawn::Station("pew"));
    c.spawn(ch0 + 104, y2, Spawn::Station("pew"));
    c.spawn(ch0 + 156, y2, Spawn::Station("choir_book"));
    c.spawn(ch0 + 200, y2, Spawn::Station("brazier"));
    c.spawn(ch0 + 24, y2, Spawn::Station("stone_urn"));
    c.spawn(ch0 + 156, y_sky - 14, Spawn::Hanging(HangingKind::Chandelier, 78));
    c.spawn(ch0 + 86, y_via, Spawn::Station("folio_case"));
    // A lone cantor. The organ loft is a way past the fight.
    c.spawn(ch0 + 216, y2, Spawn::Creature("skeleton_mage"));

    // TOWER #2: Shattered Chapel Bell-Lantern Spire (`1120..1280`, rising to `1768`!).
    let (cs0, cs1) = (1120, 1280);
    c.rect(cs0, y_sky, cs1, y_ch_sp + 56, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(cs0 + 12, y_sky, cs1 - 12, y_ch_sp - 10, SiteMat::Air, SiteMat::StoneWall);
    c.rect(cs0 + 12, y_ch_sp, cs1 - 12, y_ch_sp + 52, SiteMat::Air, SiteMat::Air);
    c.citadel_door(cs0, y_sky, SiteMat::StoneWall);
    c.citadel_door(cs1 - 8, y_sky, SiteMat::StoneWall);
    c.citadel_arcade_arch((cs0 + cs1) / 2, y_ch_sp, 36, 26, 42, 12, y_ch_sp + 52, SiteMat::Ashlar, SiteMat::SculptedStone);
    c.pitched_roof(cs0 - 4, cs1 + 4, y_ch_sp + 52, 96, 8, SiteMat::Slate, SiteMat::StoneWall, SiteMat::Timber);
    c.stair_shaft(1136, 1188, y_via, y_sky, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(1200, 1252, y_sky, y_ch_sp, 36, SiteMat::StoneWall);
    c.spawn((cs0 + cs1) / 2, y_ch_sp + 46, Spawn::Hanging(HangingKind::Lantern, 32));
    c.spawn(cs0 + 44, y_ch_sp, Spawn::Chest);
    c.spawn(cs0 + 96, y_ch_sp + 24, Spawn::Creature("vampire_bat"));
    c.spawn(cs1 - 48, y_sky, Spawn::Creature("skeleton_archer"));

    // =========================================================================
    // 4. TIER 3 (`y3 = 1152`): SOARING VAULTED GREAT HALL & ROOFTOP RAFTERS (1360..2048)
    // =========================================================================
    let gh_peak = 152;
    c.rect(gh0, y3, gh1, y_gh_eave, SiteMat::Ashlar, SiteMat::KeepWall);
    c.rect(gh0 + 12, y3, gh1 - 12, y_gh_eave - 8, SiteMat::Air, SiteMat::KeepWall);
    // Exterior West Flying Buttress & Timber Siege Scaffolding climbing Chapel Roof (`1480`) → Great Hall Roof (`1568`)!
    c.buttress(gh0 - 2, y_sky, 92, -1, 18, SiteMat::SculptedStone);
    for &(px, top_y) in &[(gh0 - 44, y_gh_eave + 4), (gh0 - 20, y_gh_eave + 4)] {
        for ly in y_sky..top_y {
            c.set_bg(px, ly, SiteMat::Timber);
            c.set_bg(px + 1, ly, SiteMat::Timber);
        }
    }
    for (py, x_off) in [(1512, 48), (1548, 36)] {
        c.platform(gh0 - x_off, gh0 - x_off + 36, py);
    }
    // Gothic stone shoulder pinnacles crowning the Great Hall.
    for px in [gh0 + 6, gh1 - 6] {
        for dy in 0..48 {
            let hw = ((48 - dy) * 7 / 48).max(1);
            for dx in -hw..=hw {
                c.set(px + dx, y_gh_eave + dy, SiteMat::SculptedStone, SiteMat::SculptedStone);
            }
        }
        for dy in 0..12 {
            c.set_bg(px, y_gh_eave + 48 + dy, SiteMat::Basalt);
        }
    }
    c.pitched_roof(gh0 - 6, gh1 + 6, y_gh_eave, gh_peak, 14, SiteMat::Slate, SiteMat::KeepWall, SiteMat::Timber);

    // TWO organic curved roof skylight collapses — drop straight onto High Rafters (`y_rafter = 1512`)!
    for &(rcx, rad) in &[(1520i32, 36i32), (1888, 34)] {
        for dx in -rad..=rad {
            let lx = rcx + dx;
            let roof_y = Canvas::roof_underside(gh0 - 6, gh1 + 6, y_gh_eave, gh_peak, 14, lx);
            let t = dx.abs() as f32 / rad as f32;
            let jag = ((hash(&[seed, 0x640, lx as u64]) % 9) as i32) - 4;
            let drop = (((1.0 - t * t) * 32.0) as i32 + jag).max(4);
            let bot = (roof_y - drop).max(y_gh_eave - 8);
            for ly in bot..(y_gh_eave + gh_peak + 16) {
                let rafter = (lx - rcx).abs() > rad - 8 && ly < roof_y + 3 && (lx + ly) % 5 == 0;
                if !rafter {
                    c.set(lx, ly, SiteMat::Air, SiteMat::Air);
                }
            }
        }
        for dx in -22i32..=22 {
            let mh = (10 - dx.abs() * 10 / 23).max(0);
            for dy in 0..mh {
                c.set_fg(rcx + dx, y3 + dy, if (dx + dy) & 3 == 0 { SiteMat::Stone } else { SiteMat::Gravel });
            }
        }
    }

    // Soaring Great Hall nave interior (`bg` fluted colonnades, stained lancets & monumental Rose Window).
    for px in [1468, 1580, 1828, 1940] {
        c.reeded_column(px, y3, y_gh_eave - y3 - 10, 10);
    }
    for (wx, glass) in [
        (1416, SiteMat::DiamondPane),
        (1524, SiteMat::MoonGlass),
        (1884, SiteMat::MoonGlass),
        (1992, SiteMat::DiamondPane),
    ] {
        c.lancet_window(wx, y3 + 48, 12, 96, SiteMat::SculptedStone, glass);
    }
    c.arcade(1580, 1828, y3 + 126, 61);
    c.bg_niche(1704, y3 + 12, 52, 144, SiteMat::SculptedStone, SiteMat::CryptStone);

    // Royal Throne Dais (`1644..1764` — towering Gothic Throne + full-size Plate Armor Knights + Tapestries!).
    c.rect(1636, y3, 1772, y3 + 8, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.rect(1664, y3 + 8, 1744, y3 + 12, SiteMat::SculptedStone, SiteMat::SculptedStone);
    c.spawn(1704, y3 + 12, Spawn::Station("throne"));
    c.spawn(1650, y3 + 8, Spawn::Station("brazier"));
    c.spawn(1758, y3 + 8, Spawn::Station("brazier"));
    c.spawn(1612, y3, Spawn::Station("armor_stand"));
    c.spawn(1796, y3, Spawn::Station("armor_stand"));
    c.spawn(1580, y3 + 48, Spawn::Station("royal_standard"));
    c.spawn(1828, y3 + 48, Spawn::Station("royal_standard"));
    c.spawn(1468, y3 + 48, Spawn::Station("tapestry_gold"));
    c.spawn(1940, y3 + 48, Spawn::Station("tapestry_gold"));
    c.spawn(1676, y3 + 12, Spawn::Chest);

    // Paired chandeliers flank the central chain and landing.
    // Leave the two skylight rubble piles free of furniture.
    c.spawn(1576, y3, Spawn::Station("vigil_table"));
    c.spawn(1832, y3, Spawn::Station("silver_supper"));
    c.spawn(1460, y3, Spawn::Station("stone_urn"));
    c.spawn(1948, y3, Spawn::Station("stone_urn"));
    c.spawn(1524, y_rafter - 2, Spawn::Hanging(HangingKind::Chandelier, 108));
    // The central chain follows the lead seam down to a narrow landing.
    c.platform(1684, 1725, y_gh2 + 44);
    c.spawn(1704, y_gh_eave - 8, Spawn::Hanging(HangingKind::Chain, 152));
    c.spawn(1884, y_rafter - 2, Spawn::Hanging(HangingKind::Chandelier, 108));

    // Grand East Chancel Stair inside Great Hall climbing +64 UP (`1152 → 1216`) into Tier 4 Inner Keep!
    for step in 0..8 {
        let sx0 = 1972 + step * 8;
        let sy = y3 + (step + 1) * 8;
        c.rect(sx0, y3, sx0 + 8, sy, SiteMat::CarvedStone, SiteMat::CarvedStone);
    }
    c.rect(2036, y3, gh1, y4, SiteMat::CarvedStone, SiteMat::CarvedStone);

    // Upper Choir Galleries (`y_gh2 = 1360`), Catwalk & High Timber Rafters (`y_rafter = 1512`)!
    c.rect(gh0 + 10, y_gh2 - 8, 1544, y_gh2, SiteMat::Ashlar, SiteMat::Ashlar);
    c.rect(1864, y_gh2 - 8, gh1 - 10, y_gh2, SiteMat::Ashlar, SiteMat::Ashlar);
    c.platform(1544, 1864, y_gh2 - 4);
    c.platform(1464, 1608, y_rafter);
    c.platform(1800, 1944, y_rafter);
    c.stair_shaft(1380, 1436, y3, y_gh2, SiteMat::Keep);
    c.stair_shaft(1392, 1448, y_gh2, y_rafter, SiteMat::Keep);
    c.platform(1448, 1464, y_rafter);
    c.choir(seed, y_gh2);
    let council_well = hash(&[seed, 0xC0DE]) & 1 == 0;
    if council_well {
        // An intact upper processional walk skips the chapel and the
        // throne dais. Other castles have a broken end, reached from below.
        c.platform(1156, 1224, y_via - 4);
        c.platform(1224, 1280, y_via + 20);
        c.platform(1280, 1352, y_gh2 - 4);
    } else {
        c.platform(1300, 1352, y_gh2 - 4);
        c.platform(1156, 1184, y_via - 4);
    }
    c.spawn(1492, y_rafter + 4, Spawn::Chest);

    c.citadel_door(gh0, y3, SiteMat::KeepWall);
    c.citadel_door(gh0, y_gh2, SiteMat::KeepWall);

    // The throne belongs to the knight. The choir is a vantage point
    // where the player can see the duel before committing to the drop.
    c.spawn(1732, y3 + 12, Spawn::Creature("dread_knight"));
    c.spawn(if council_well { 1516 } else { 1892 }, y_rafter + 32, Spawn::Creature("vampire_bat"));

    // =========================================================================
    // 5. Inner Keep. Three floors and a roof walk above the service wing.
    // =========================================================================
    c.rect(ek0, y4, ek1, y_ek_top, SiteMat::Ashlar, SiteMat::KeepWall);
    c.rect(ek0 + 10, y4, ek1 - 10, y_gh2 - 10, SiteMat::Air, SiteMat::KeepWall);
    c.rect(ek0 + 10, y_gh2, ek1 - 10, y_ek3 - 10, SiteMat::Air, SiteMat::WoodWall);
    c.rect(ek0 + 10, y_ek3, ek1 - 10, y_ek_top - 10, SiteMat::Air, SiteMat::WoodWall);
    // Double-height Grand Library (`2640..2774`, spanning BOTH Floor 2 & Floor 3 `1360..1638`!).
    c.rect(2640, y_gh2, ek1 - 10, y_ek_top - 10, SiteMat::Air, SiteMat::WoodWall);
    c.rect(2640, y_ek3 - 8, 2720, y_ek3, SiteMat::Planks, SiteMat::WoodWall); // Library mezzanine!
    c.stair_shaft(2716, 2772, y_gh2, y_ek3, SiteMat::WoodWall);

    // Cut Great Hall <-> Inner Keep doors AFTER Keep walls exist so they are 100% passable!
    c.citadel_door(gh1 - 8, y4, SiteMat::KeepWall);
    c.citadel_door(gh1 - 8, y_gh2, SiteMat::WoodWall);

    // Exterior East Buttress Scaffolding climbing Great Hall Roof (`1568`) → Inner Keep Roof (`1648`)!
    c.buttress(ek0 - 2, y_gh_eave, 84, -1, 14, SiteMat::SculptedStone);
    for (py, x_off) in [(1604, 40), (1640, 28)] {
        c.platform(ek0 - x_off, ek0 - x_off + 36, py);
    }

    // Below the public rooms, open the drill floor to the armoury
    // or the larder to the barracks. The remaining doors seal the wing.
    let boundaries = if council_well { [2368, 2576] } else { [2240, 2368] };
    for x in boundaries {
        c.rect(x, y4, x + 10, y_gh2 - 10, SiteMat::Ashlar, SiteMat::KeepWall);
        c.citadel_door(x, y4, SiteMat::KeepWall);
    }
    let open = if council_well { 2244 } else { 2580 };
    c.reeded_column(open, y4, 104, 6);
    c.arcade(open - 88, open, y4 + 93, 32);
    c.arcade(open, open + 88, y4 + 93, 32);
    if council_well {
        c.rect_fg(2576, y4 + 64, 2586, y4 + 112, SiteMat::FalseAshlar);
    }

    // Room 1A: Royal Armory (`2058..2240`)
    c.spawn(2092, y4, Spawn::Station("armor_stand"));
    c.spawn(2144, y4, Spawn::Station("weapon_rack"));
    c.spawn(2192, y4, Spawn::Station("anvil"));
    c.spawn(2216, y4, Spawn::Chest);
    c.bg_niche(2092, y4, 25, 86, SiteMat::CarvedStone, SiteMat::KeepWall);
    c.lancet_window(2194, y4 + 34, 7, 76, SiteMat::CarvedStone, SiteMat::DiamondPane);
    c.spawn(2148, y_gh2 - 12, Spawn::Hanging(HangingKind::Lantern, 42));
    c.spawn(2160, y4, Spawn::Creature("armored_skeleton"));

    // In the barracks plan, the primary stair opens into the gallery
    // at the west end. The guard room below the council is a blind vault.
    let stair = if council_well { 2256 } else { 2104 };
    c.stair_shaft(stair, stair + 48, y4, y_gh2, SiteMat::Keep);
    c.spawn(2320, y_gh2 - 12, Spawn::Hanging(HangingKind::Chain, 54));
    if !council_well {
        c.spawn(2316, y4, Spawn::Chest);
        c.spawn(2280, y4, Spawn::Station("weapon_rack"));
    }

    // Room 1C: Kitchen and split-level pantry loft.
    // A deep pantry or a short larder. Place the windows, access
    // platforms and provisions relative to the same loft edge.
    let loft = if hash(&[seed, 0xF00D]) & 1 == 0 { 2456 } else { 2488 };
    // Where the barracks and larder share a room, the partition no
    // longer carries the loft. An open timber gallery replaces the slab.
    if council_well {
        c.rect(loft, y4 + 60, 2576, y4 + 66, SiteMat::Planks, SiteMat::KeepWall);
    } else {
        c.platform(loft, 2586, y4 + 62);
        c.rect_bg(loft + 3, y4, loft + 10, y4 + 62, SiteMat::Timber);
    }
    c.platform(loft - 44, loft, y4 + 30);
    c.platform(loft - 44, loft, y4 + 62);
    c.spawn(2408, y4, Spawn::Station("hearth"));
    c.spawn(2456, y4, Spawn::Station("barrel"));
    c.spawn(2488, y4, Spawn::Station("crate"));
    c.lancet_window(loft + 16, y4 + 76, 7, 44, SiteMat::Timber, SiteMat::DiamondPane);
    c.spawn(loft + 40, y4 + 66, Spawn::Station("crate"));
    c.spawn(2550, y4 + 66, Spawn::Chest);
    c.spawn(loft - 32, y_gh2 - 12, Spawn::Hanging(HangingKind::Lantern, 38));

    // Room 1D: Garrison Barracks (`2586..2774`)
    c.spawn(2620, y4, Spawn::Station("bed"));
    c.spawn(2680, y4, Spawn::Station("oak_table"));
    c.spawn(2651, y4, Spawn::Station("velvet_chair"));
    c.spawn(2702, y4 + 60, Spawn::Station("royal_standard"));
    c.lancet_window(2652, y4 + 34, 8, 72, SiteMat::CarvedStone, SiteMat::DiamondPane);
    c.spawn(2660, y4, Spawn::Creature(if council_well { "skeleton" } else { "armored_skeleton" }));
    c.stair_shaft(2716, 2772, y4, y_gh2, SiteMat::Keep);

    // Each plan opens one chamber through the attic, and removes its
    // adjacent partition. The lift, upper crossing and furniture follow it.
    c.keep_gallery(y_gh2, council_well);

    // Lower library (`2642..2774`)
    c.wainscot(2642, 2774, y_gh2);
    c.bg_bookshelf(2648, y_gh2 + 48, 2684, y_ek_top - 18);
    c.lancet_window(2742, y_ek3 + 26, 8, 82, SiteMat::CarvedStone, SiteMat::DiamondPane);
    c.spawn(2664, y_gh2, Spawn::Station("choir_book"));
    c.spawn(2692, y_gh2, Spawn::Chest);
    // The false treasure is an alternative to the archivist, never both.
    if council_well {
        c.spawn(2732, y_gh2, Spawn::Creature("mimic"));
    }

    // Bedchamber, attic crossing and library mezzanine.
    c.rect(2256, y_ek3, 2266, y_ek_top - 10, SiteMat::Ashlar, SiteMat::WoodWall);
    c.rect(2632, y_ek3, 2642, y_ek_top - 10, SiteMat::Ashlar, SiteMat::WoodWall);
    c.citadel_door(2256, y_ek3, SiteMat::WoodWall);
    c.citadel_door(2632, y_ek3, SiteMat::WoodWall);
    // The council plan has a trapdoor to the portrait gallery.
    if council_well {
        c.stair_shaft(2068, 2124, y_gh2, y_ek3, SiteMat::Keep);
    }
    c.rosette(2208, y_ek3 + 83, 25);
    c.wainscot(2058, 2256, y_ek3);
    c.spawn(2168, y_ek3, Spawn::Station("bed"));
    c.spawn(2220, y_ek3, Spawn::Station("hearth"));
    c.spawn(2152, y_ek3 + 38, Spawn::Station("lady_portrait"));
    c.spawn(2072, y_ek3, Spawn::Chest);
    c.spawn(2192, y_ek3, Spawn::Creature("chain_wraith"));

    // The attic stores occupy only the side opposite the tall chamber.
    let store = if council_well { 2552 } else { 2332 };
    c.spawn(store - 24, y_ek3, Spawn::Station("crate"));
    c.spawn(store + 4, y_ek3, Spawn::Station("barrel"));
    c.spawn(store + 38, y_ek3, Spawn::Chest);
    c.spawn(store, y_ek_top - 12, Spawn::Hanging(HangingKind::Cage, 54));
    c.platform(2368, 2544, y_ek3 + 58);
    c.platform(2324, 2368, y_ek3 + 30);
    c.platform(2544, 2588, y_ek3 + 30);
    c.spawn(store, y_ek3 + 92, Spawn::Creature("vampire_bat"));

    // Upper Library Mezzanine (`2642..2774`) stepping +16 UP (`1504 → 1520`) into Clock Spire Level 3!
    c.rect(2752, y_ek3, 2768, y_ek3 + 8, SiteMat::CarvedStone, SiteMat::WoodWall);
    c.rect(2760, y_ek3 + 8, 2776, y_sp3, SiteMat::CarvedStone, SiteMat::WoodWall);
    c.spawn(2676, y_ek3, Spawn::Station("folio_case"));

    // Playable Keep Battlement Roof (`y_ek_top = 1648`) with steep gable dormer & ladder hatch!
    c.corbeled_battlement(ek0, ek1, y_ek_top, 10, 8, 12, SiteMat::Ashlar, seed ^ 0xD1);
    c.rect_fg(ek0, y_ek_top, ek1, y_ek_top + 68, SiteMat::Air);
    for lx in ek0..ek1 {
        let off = (lx - ek0).rem_euclid(20);
        let bh = if off < 12 { 14 } else { 7 };
        for dy in 0..bh {
            c.set_bg(lx, y_ek_top + dy, SiteMat::Ashlar);
        }
    }
    c.stair_shaft_with_headroom(2656, 2712, y_ek3, y_ek_top, 36, SiteMat::Keep);
    c.rect_fg(2656, y_ek_top - 10, 2712, y_ek_top + 44, SiteMat::Air);
    c.platform(2656, 2712, y_ek_top - 4);
    // Decorative pitched slate gable rising in `bg` behind the Keep Roof walk (100% walkable!).
    let (gx0, gx1) = (ek0 + 180, ek0 + 520);
    let gcx = (gx0 + gx1) / 2;
    let ghalf = (gx1 - gx0) / 2;
    for lx in gx0..=gx1 {
        let gh = (88 * (ghalf - (lx - gcx).abs()).max(0)) / ghalf;
        for dy in 0..gh {
            let rim = dy >= gh - 6;
            c.set_bg(lx, y_ek_top + 10 + dy, if rim { SiteMat::Slate } else { SiteMat::StoneWall });
        }
    }
    c.spawn(ek0 + 140, y_ek_top, Spawn::Station("ballista"));
    c.spawn(ek0 + 480, y_ek_top, Spawn::Station("brazier"));
    c.spawn(ek0 + 360, y_ek_top, Spawn::Creature("skeleton_archer"));

    // =========================================================================
    // 6. TOWER #3: COLOSSAL CLOCK & SOVEREIGN BELL SPIRE (2784..3072, peak 2368!)
    //    7 stacked vertical levels rising +1,344 cells above the West Causeway!
    // =========================================================================
    c.rect(sp0, y4, sp1, y_sp6 + 136, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(sp0 + 14, y4, sp1 - 14, y_sp2 - 10, SiteMat::Air, SiteMat::StoneWall);
    c.rect(sp0 + 14, y_sp2, sp1 - 14, y_sp3 - 10, SiteMat::Air, SiteMat::StoneWall);
    c.rect(sp0 + 14, y_sp3, sp1 - 14, y_sp4 - 10, SiteMat::Air, SiteMat::StoneWall);
    c.rect(sp0 + 14, y_sp4, sp1 - 14, y_sp5 - 10, SiteMat::Air, SiteMat::StoneWall);
    c.rect(sp0 + 14, y_sp5, sp1 - 14, y_sp6 - 10, SiteMat::Air, SiteMat::StoneWall);
    // Open Triple-Arched Sovereign Belfry Crown (`y_sp6 = 2040..2176`)!
    c.rect(sp0 + 14, y_sp6, sp1 - 14, y_sp6 + 130, SiteMat::Air, SiteMat::Air);
    c.buttress(sp1, y4, 320, 1, 20, SiteMat::SculptedStone);

    // Cut all Clock Spire exterior doors cleanly AFTER walls exist!
    c.citadel_door(sp0, y4, SiteMat::StoneWall); // From Inner Keep Barracks
    c.citadel_door(sp1 - 8, y4, SiteMat::StoneWall); // Out East toward Cloister descent!
    c.citadel_door(sp0, y_sp3, SiteMat::StoneWall); // From Upper Library Mezzanine!
    c.citadel_door(sp1 - 8, y_sp3, SiteMat::StoneWall); // Out East onto High Flying Bridge!
    // Keep Roof (`1648`) steps +24 UP (`1648 → 1672`) straight into Clock Spire Level 4 (`y_sp4 = 1672`)!
    for step in 0..3 {
        let sx0 = ek1 - 32 + step * 8;
        let sy = y_ek_top + (step + 1) * 8;
        c.rect(sx0, y_ek_top, sx0 + 8, sy, SiteMat::Ashlar, SiteMat::Ashlar);
    }
    c.rect(ek1 - 8, y_ek_top, sp0 + 4, y_sp4, SiteMat::Ashlar, SiteMat::Ashlar);
    c.citadel_door(sp0, y_sp4, SiteMat::StoneWall);

    // Level 1 (`1216`): Spire Base Vault
    c.spawn(sp0 + 56, y4, Spawn::Station("armor_stand"));
    c.spawn(sp1 - 56, y4, Spawn::Station("armor_stand"));
    c.spawn((sp0 + sp1) / 2, y4, Spawn::Station("brazier"));
    c.spawn(sp0 + 102, y4, Spawn::Creature("armored_skeleton"));

    // Level 2 (`1368`): Pendulum Gallery (swaying cages & chains!)
    c.lancet_window(sp0 + 62, y_sp2 + 24, 7, 56, SiteMat::SculptedStone, SiteMat::LeadedGlass);
    c.lancet_window(sp1 - 62, y_sp2 + 24, 7, 56, SiteMat::SculptedStone, SiteMat::LeadedGlass);
    c.spawn(sp0 + 86, y_sp3 - 12, Spawn::Hanging(HangingKind::Cage, 72));
    c.spawn(sp1 - 86, y_sp3 - 12, Spawn::Hanging(HangingKind::Chain, 84));
    c.spawn(sp0 + 180, y_sp2, Spawn::Creature("skeleton_archer"));

    // Level 3 (`1520`): Lower Gearworks (`clockwork_gear_bg` interlocking gears!)
    c.clockwork_gear_bg(sp0 + 88, y_sp3 + 72, 32);
    c.clockwork_gear_bg(sp1 - 80, y_sp3 + 64, 24);
    c.spawn(sp0 + 68, y_sp3, Spawn::Station("crate"));
    c.spawn((sp0 + sp1) / 2, y_sp3 + 64, Spawn::Creature("vampire_bat"));

    // Level 4 (`1672..1880` — 208 tall!): GRAND ROSE CLOCKFACE CHAMBER!
    let sp_mid = (sp0 + sp1) / 2;
    c.clockwork_gear_bg(sp0 + 86, y_sp4 + 92, 42);
    c.clockwork_gear_bg(sp1 - 84, y_sp4 + 128, 30);
    c.clockwork_gear_bg(sp_mid, y_sp4 + 152, 22);
    c.rosette(sp_mid, y_sp4 + 104, 44);
    c.platform(sp0 + 14, sp0 + 112, y_sp4 + 96); // Mid clockwork catwalk!
    c.platform(sp1 - 112, sp1 - 14, y_sp4 + 96);
    c.spawn(sp0 + 60, y_sp4 + 100, Spawn::Chest);
    c.spawn(sp1 - 64, y_sp4, Spawn::Station("brazier"));
    c.spawn(sp_mid, y_sp4 + 100, Spawn::Creature("chain_wraith"));

    // Level 5 (`1880`): High Watch-Parapet WITH JUTTING EXTERIOR BALCONIES West & East!
    c.rect(sp0 - 48, y_sp5 - 10, sp0, y_sp5, SiteMat::Ashlar, SiteMat::Ashlar);
    c.rect(sp1, y_sp5 - 10, sp1 + 48, y_sp5, SiteMat::Ashlar, SiteMat::Ashlar);
    for bx in [sp0 - 46, sp1 + 42] {
        for dy in 0..16 {
            c.set_bg(bx, y_sp5 + dy, SiteMat::SculptedStone);
            c.set_bg(bx + 2, y_sp5 + dy, SiteMat::SculptedStone);
        }
    }
    c.citadel_door(sp0, y_sp5, SiteMat::StoneWall);
    c.citadel_door(sp1 - 8, y_sp5, SiteMat::StoneWall);
    c.lancet_window(sp_mid, y_sp5 + 24, 10, 68, SiteMat::SculptedStone, SiteMat::StainedGlass);
    c.spawn(sp0 - 24, y_sp5, Spawn::Station("brazier"));
    c.spawn(sp1 + 24, y_sp5, Spawn::Station("brazier"));
    c.spawn(sp_mid, y_sp5, Spawn::Station("armor_stand"));
    c.spawn(sp1 - 64, y_sp5, Spawn::Creature("skeleton_archer"));

    // Level 6 (`2040..2176`): OPEN TRIPLE-ARCHED SOVEREIGN BELFRY CROWN + Giant Bell + Steep Steeple (`2368`!)
    for ax in [sp0 + 58, sp_mid, sp1 - 58] {
        c.citadel_arcade_arch(ax, y_sp6, 26, 56, 86, 14, y_sp6 + 130, SiteMat::Ashlar, SiteMat::SculptedStone);
    }
    c.hanging_bell_bg(sp_mid, y_sp6 + 122);
    for px in [sp0 + 6, sp1 - 6] {
        for dy in 0..44 {
            let hw = ((44 - dy) * 6 / 44).max(1);
            for dx in -hw..=hw {
                c.set(px + dx, y_sp6 + 130 + dy, SiteMat::SculptedStone, SiteMat::SculptedStone);
            }
        }
    }
    c.pitched_roof(sp0 - 8, sp1 + 8, y_sp6 + 130, 190, 12, SiteMat::Slate, SiteMat::StoneWall, SiteMat::Timber);

    // Staggered Spiral Stair-Shafts climbing ALL 7 levels + Giant 500-Cell Climbable Anchor Chain!
    c.stair_shaft(sp0 + 18, sp0 + 74, y4, y_sp2, SiteMat::StoneWall);
    c.stair_shaft(sp1 - 74, sp1 - 18, y_sp2, y_sp3, SiteMat::StoneWall);
    c.stair_shaft(sp0 + 18, sp0 + 74, y_sp3, y_sp4, SiteMat::StoneWall);
    c.stair_shaft(sp1 - 74, sp1 - 18, y_sp4, y_sp5, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(sp0 + 18, sp0 + 74, y_sp5, y_sp6, 44, SiteMat::StoneWall);
    // Clear open vertical chain-well down the center (`sp_mid - 16 .. sp_mid + 16`) from `y_sp5 - 12` to `y_sp2 + 12`!
    for fy in [y_sp4, y_sp3] {
        c.rect_fg(sp_mid - 16, fy - 12, sp_mid + 16, fy + 4, SiteMat::Air);
        c.platform(sp_mid - 16, sp_mid + 16, fy - 4);
    }
    c.spawn(sp_mid, y_sp5 - 12, Spawn::Hanging(HangingKind::ClimbChain, 488));
    c.spawn(sp0 + 58, y_sp6 + 114, Spawn::Hanging(HangingKind::Lantern, 42));
    c.spawn(sp1 - 58, y_sp6 + 114, Spawn::Hanging(HangingKind::Lantern, 42));
    c.spawn(sp1 - 52, y_sp6, Spawn::Chest); // Sovereign's Spire Crown Chest!
    c.spawn(sp_mid, y_sp6 + 52, Spawn::Creature("frost_wraith"));

    // =========================================================================
    // 7. TOWER #4: RUINED ASTRONOMER'S TOWER (3232..3456, peak 1848!) &
    //    HIGH FLYING BRIDGE (`y_sp3 = 1520`) & STEPPED EAST CLOISTER (3072..3760)
    // =========================================================================
    // Grand stepped descent east of Clock Spire (`3072..3144`, `1216 → 1152`).
    c.rect(sp1, y3 - 8, sp1 + 20, y4, SiteMat::Ashlar, SiteMat::Ashlar);
    for step in 0..8 {
        let sx0 = sp1 + 20 + step * 8;
        let sy = y4 - (step + 1) * 8;
        c.rect(sx0, y3 - 8, sx0 + 8, sy, SiteMat::Ashlar, SiteMat::Ashlar);
    }
    c.rect(sp1 + 84, y3 - 8, at1 + 16, y3, SiteMat::Cobblestone, SiteMat::Ashlar);

    // SKY-BRIDGE #4: Dramatic High Broken Flying Bridge (`y_sp3 = 1520`, spanning `3072..3232`)!
    c.citadel_arcade_arch((sp1 + at0) / 2, y3, 68, 224, 336, 18, y_sp3 - 10, SiteMat::Ashlar, SiteMat::SculptedStone);
    c.corbeled_battlement(sp1, sp1 + 56, y_sp3, 10, 8, 12, SiteMat::Ashlar, seed ^ 0xE1);
    c.corbeled_battlement(at0 - 56, at0, y_sp3, 10, 8, 12, SiteMat::Ashlar, seed ^ 0xE2);
    c.rect_fg(sp1, y_sp3, at0, y_sp3 + 68, SiteMat::Air);
    c.platform(sp1 + 52, at0 - 52, y_sp3 - 4); // Broken timber planks over the dizzying chasm!
    c.spawn((sp1 + at0) / 2, y_sp3 - 10, Spawn::Hanging(HangingKind::Cage, 96));
    c.spawn(sp1 + 40, y_sp3 - 10, Spawn::Hanging(HangingKind::Chain, 68));
    c.spawn(at0 - 40, y_sp3, Spawn::Station("brazier"));

    // TOWER #4: Ruined Astronomer's Tower (`3232..3456`, floors `1152`, `1336`, `1520`, `1672` Open Observatory!).
    let y_at2 = 1336;
    let y_at4 = 1672;
    c.rect(at0, y3, at1, y_at4 + 72, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(at0 + 12, y3, at1 - 12, y_at2 - 10, SiteMat::Air, SiteMat::StoneWall);
    c.rect(at0 + 12, y_at2, at1 - 12, y_sp3 - 10, SiteMat::Air, SiteMat::WoodWall);
    c.rect(at0 + 12, y_sp3, at1 - 12, y_at4 - 10, SiteMat::Air, SiteMat::StoneWall);
    // Open Star-Gazing Ruined Observatory Crown (`1672..1744`) with broken half-dome!
    c.rect(at0 + 12, y_at4, at1 - 12, y_at4 + 72, SiteMat::Air, SiteMat::Air);
    c.citadel_arcade_arch((at0 + at1) / 2, y_at4, 52, 34, 54, 14, y_at4 + 68, SiteMat::Ashlar, SiteMat::SculptedStone);
    // Shattered steep roof cap (`1740..1848`) with organic ragged stargazing collapse on east slope!
    c.pitched_roof(at0 - 4, at1 + 4, y_at4 + 68, 108, 8, SiteMat::Slate, SiteMat::StoneWall, SiteMat::Timber);
    for lx in (at0 + 96)..(at1 + 6) {
        let t = (lx - (at0 + 96)) as f32 / (at1 + 6 - (at0 + 96)) as f32;
        let jag = ((hash(&[seed, 0xA7E, (lx / 3) as u64]) % 17) as i32) - 8;
        let cut_y = (y_at4 + 178 - (t * 116.0) as i32 + jag).max(y_at4 + 68);
        for ly in cut_y..(y_at4 + 186) {
            let splinter = ly < cut_y + 5 && (lx + ly) % 6 == 0;
            if !splinter {
                c.set(lx, ly, SiteMat::Air, SiteMat::Air);
            }
        }
    }
    c.citadel_door(at0, y3, SiteMat::StoneWall);
    c.citadel_door(at1 - 8, y3, SiteMat::StoneWall);
    c.citadel_door(at0, y_sp3, SiteMat::StoneWall); // Receives Flying Bridge from Clock Spire!
    c.stair_shaft(at0 + 20, at0 + 76, y3, y_at2, SiteMat::StoneWall);
    c.stair_shaft(at1 - 76, at1 - 20, y_at2, y_sp3, SiteMat::WoodWall);
    c.stair_shaft_with_headroom(at0 + 20, at0 + 76, y_sp3, y_at4, 40, SiteMat::StoneWall);
    c.lancet_window((at0 + at1) / 2, y_at2 + 24, 9, 64, SiteMat::SculptedStone, SiteMat::StainedGlass);
    c.rosette((at0 + at1) / 2, y_sp3 + 74, 28);
    // Glowing star-crystals in the Observatory!
    for cx_c in [at0 + 48, at1 - 48] {
        for dy in 0..22 {
            for dx in -(4 - dy / 6)..=(4 - dy / 6) {
                c.set_bg(cx_c + dx, y_at4 + dy, SiteMat::Crystal);
            }
        }
    }
    c.spawn(at0 + 128, y3, Spawn::Station("alembic_desk"));
    c.spawn(at0 + 108, y_at2, Spawn::Station("folio_case"));
    c.spawn(at0 + 154, y_sp3, Spawn::Station("choir_book"));
    c.spawn((at0 + at1) / 2, y_at4, Spawn::Station("arcane_altar"));
    c.spawn(at1 - 44, y_at4, Spawn::Chest);
    c.spawn((at0 + at1) / 2, y_sp3, Spawn::Creature("necromancer"));

    // East Stepped Descent (`1152 → 1088`) & Mossy Ruined Cloister (`3456..3760`)!
    c.rect(at1, y2 - 8, at1 + 20, y3, SiteMat::Ashlar, SiteMat::Ashlar);
    for step in 0..8 {
        let sx0 = at1 + 20 + step * 8;
        let sy = y3 - (step + 1) * 8;
        c.rect(sx0, y2 - 8, sx0 + 8, sy, SiteMat::Ashlar, SiteMat::Ashlar);
    }
    c.rect(at1 + 84, y2 - 8, cl1 + 8, y2, SiteMat::Cobblestone, SiteMat::Ashlar);
    for ax in [3568, 3648, 3724] {
        c.citadel_arcade_arch(ax, y2, 32, 56, 82, 14, y2 + 104, SiteMat::Ashlar, SiteMat::SculptedStone);
    }
    c.eerie_statue(3648, y2, 2, seed ^ 0xE5);
    c.spawn(3552, y2, Spawn::Station("stone_urn"));
    c.spawn(3608, y2, Spawn::Station("brazier"));
    c.spawn(3696, y2, Spawn::Station("barrel"));
    c.spawn(3616, y2, Spawn::Creature("skeleton"));

    // =========================================================================
    // 8. 552-CELL ABYSSAL HANGING OUBLIETTE PIT (`384..816`, `y = 448..1000`)
    //    Open 96-cell central vertical chasm plunging straight down between 4
    //    stacked barred prison cell tiers, 5 cuttable Hanging Iron Cages & a
    //    500-cell Climbable Heavy Anchor Chain!
    // =========================================================================
    c.vaulted_chamber(384, s2_bot - 16, 816, 1000, 14, 34, SiteMat::CryptStone, SiteMat::StoneWall);
    // Open stone-sleeved hatch dropping from West Gatehouse (`y1 = 1024`) into Oubliette!
    c.rect(476, 960, 556, y1, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(488, 544, s1_y, y1, 36, SiteMat::StoneWall);

    // 4 Stacked Prison Cell Galleries flanking the open central chasm (`516..684`)!
    for cy in [s1_y, oub_t2, oub_t3] {
        c.rect(398, cy - 8, 516, cy, SiteMat::CryptStone, SiteMat::CryptStone);
        c.rect(684, cy - 8, 802, cy, SiteMat::CryptStone, SiteMat::CryptStone);
        c.bg_niche(450, cy + 14, 16, 52, SiteMat::SculptedStone, SiteMat::Basalt);
        c.bg_niche(748, cy + 14, 16, 52, SiteMat::SculptedStone, SiteMat::Basalt);
        c.spawn(424, cy + 32, Spawn::Station("shackles"));
        c.spawn(772, cy + 32, Spawn::Station("shackles"));
    }
    // Staggered wooden gallows ledges hugging the chasm edges so EVERY cell is reachable
    // BOTH by swinging/climbing the central 500-cell chain AND by ledge-hopping!
    for &(px0, px1, py) in &[
        (516, 568, 484),
        (632, 684, 520),
        (516, 568, 556),
        (632, 684, 580),
        (516, 568, 580),
        (632, 684, 620),
        (516, 568, 656),
        (632, 684, 692),
        (516, 568, 716),
        (632, 684, 716),
        (516, 568, 756),
        (632, 684, 792),
        (516, 568, 828),
        (632, 684, 852),
        (516, 568, 852),
        (632, 684, 896),
    ] {
        c.platform(px0, px1, py);
    }
    // Short projecting gallows planks into the abyss (leaving an open vertical chute at `580..620`!)
    c.platform(568, 594, 852);
    c.platform(606, 632, 716);
    c.platform(568, 594, 580);

    // Giant 500-cell Climbable Anchor Chain plunging straight down `x = 600`!
    c.spawn(600, 982, Spawn::Hanging(HangingKind::ClimbChain, 496));
    // 5 Swaying Cuttable Hanging Iron Cages & clanking dungeon chains!
    c.spawn(544, 980, Spawn::Hanging(HangingKind::Cage, 88));
    c.spawn(656, 980, Spawn::Hanging(HangingKind::Cage, 134));
    c.spawn(560, oub_t2 - 10, Spawn::Hanging(HangingKind::Cage, 78));
    c.spawn(648, oub_t2 - 10, Spawn::Hanging(HangingKind::Cage, 110));
    c.spawn(556, oub_t3 - 10, Spawn::Hanging(HangingKind::Cage, 68));
    c.spawn(628, 980, Spawn::Hanging(HangingKind::Chain, 76));
    c.spawn(532, oub_t3 - 10, Spawn::Hanging(HangingKind::Chain, 62));
    c.spawn(668, oub_t3 - 10, Spawn::Hanging(HangingKind::Lantern, 50));

    c.spawn(424, s1_y, Spawn::Station("bed"));
    c.spawn(464, s1_y, Spawn::Station("crate"));
    c.spawn(428, oub_t2, Spawn::Chest);
    c.spawn(470, oub_t2, Spawn::Station("stone_urn"));
    c.spawn(736, oub_t2, Spawn::Station("crate"));
    c.spawn(428, oub_t3, Spawn::Station("bed"));
    c.spawn(740, oub_t3, Spawn::Chest);
    c.spawn(464, s2_bot, Spawn::Station("brazier"));
    c.spawn(544, s2_bot, Spawn::Station("stone_urn"));
    c.spawn(486, s1_y, Spawn::Creature("zombie"));
    c.spawn(732, oub_t2, Spawn::Creature("rat_lithe"));
    c.spawn(600, oub_t2 + 40, Spawn::Creature("gnasher"));
    c.spawn(460, oub_t3, Spawn::Creature("skeleton"));
    c.spawn(540, s2_bot, Spawn::Creature("zombie_crimson"));
    c.spawn(648, s2_bot, Spawn::Creature("drowned"));

    // =========================================================================
    // 9. STRATUM 1 (`y = 856..888`): GUARDHOUSE, PROVISION VAULTS & KEEP UNDERCROFT
    // =========================================================================
    c.vaulted_chamber(804, s1_y - 14, 1416, s1_y + 156, 14, 28, SiteMat::CryptStone, SiteMat::StoneWall);
    c.vaulted_chamber(1404, s1_e - 14, 2088, s1_e + 144, 14, 24, SiteMat::CryptStone, SiteMat::StoneWall);
    c.vaulted_chamber(2076, s1_y - 14, 2988, s1_y + 156, 14, 28, SiteMat::CryptStone, SiteMat::StoneWall);
    // Stepped stone thresholds between Stratum 1 vaults (`856 ↔ 888 ↔ 856`)!
    for step in 0..4 {
        c.rect(1364 + step * 10, s1_y, 1416, s1_y + (step + 1) * 8, SiteMat::CryptStone, SiteMat::CryptStone);
        c.rect(2076, s1_y, 2124 - step * 10, s1_y + (step + 1) * 8, SiteMat::CryptStone, SiteMat::CryptStone);
    }
    c.wooden_door(812, s1_y, SiteMat::StoneWall); // Joins Oubliette East Top Cell!
    c.wooden_door(1408, s1_e, SiteMat::StoneWall);
    c.wooden_door(2080, s1_e, SiteMat::StoneWall);

    // Guardhouse Warden Mezzanine (`1088..1312, y = 928`).
    c.rect(1088, s1_y + 68, 1312, s1_y + 74, SiteMat::Planks, SiteMat::StoneWall);
    c.platform(1048, 1088, s1_y + 36);
    c.platform(1048, 1088, s1_y + 70);
    c.spawn(1196, s1_y + 74, Spawn::Station("war_table"));
    c.spawn(1276, s1_y + 74, Spawn::Chest);
    c.spawn(1140, s1_y + 74, Spawn::Creature("skeleton_archer"));

    // THREE surface descents into Stratum 1: Chapel Altar Crypt (`1132`), Keep Armory (`2180`), & Clock Spire Basement (`2884`)!
    c.rect(1120, s1_y + 140, 1200, y2, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(1132, 1188, s1_y, y2, 36, SiteMat::StoneWall);
    c.rect(2168, s1_y + 140, 2248, y4, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(2180, 2236, s1_y, y4, 36, SiteMat::StoneWall);
    c.rect(2872, s1_y + 140, 2952, y4, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(2884, 2940, s1_y, y4, 36, SiteMat::StoneWall);

    c.spawn(900, s1_y, Spawn::Station("armor_stand"));
    c.spawn(956, s1_y, Spawn::Station("weapon_rack"));
    c.spawn(1024, s1_y, Spawn::Station("brazier"));
    c.spawn(1000, s1_y + 140, Spawn::Hanging(HangingKind::Chain, 54));
    c.spawn(1220, s1_y, Spawn::Creature("armored_skeleton"));

    for bx in [1496, 1524, 1552] {
        c.spawn(bx, s1_e, Spawn::Station("barrel"));
    }
    c.spawn(1624, s1_e, Spawn::Station("crate"));
    c.spawn(1664, s1_e, Spawn::Prop("tnt_barrel"));
    c.spawn(1960, s1_e, Spawn::Station("alembic_desk"));
    c.spawn(1600, s1_e + 128, Spawn::Hanging(HangingKind::Lantern, 46));
    c.spawn(1820, s1_e + 128, Spawn::Hanging(HangingKind::Lantern, 46));
    c.spawn(1612, s1_e, Spawn::Creature("zombie_warlock"));
    c.spawn(1920, s1_e, Spawn::Creature("skeleton"));

    // Inner Keep Undercroft (`2088..2976`): Armory vault + secret FalseWall!
    c.rect(2520, s1_y, 2532, s1_y + 132, SiteMat::CryptStone, SiteMat::StoneWall);
    c.wooden_door(2520, s1_y, SiteMat::StoneWall);
    c.spawn(2320, s1_y, Spawn::Station("armor_stand"));
    c.spawn(2376, s1_y, Spawn::Station("weapon_rack"));
    c.spawn(2448, s1_y, Spawn::Station("brazier"));
    c.spawn(2680, s1_y, Spawn::Station("barrel"));
    c.spawn(2708, s1_y, Spawn::Station("crate"));
    c.spawn(2780, s1_y, Spawn::Chest);
    c.spawn(2412, s1_y + 140, Spawn::Hanging(HangingKind::Cage, 58));
    c.spawn(2660, s1_y + 140, Spawn::Hanging(HangingKind::Lantern, 46));
    c.spawn(2360, s1_y, Spawn::Creature("armored_skeleton"));
    c.spawn(2700, s1_y, Spawn::Creature("skeleton_mage"));

    // =========================================================================
    // 10. STRATUM 2 (`y = 448..816`): SOARING DROWNED CISTERN &
    //     THE 3-TIER WINDING BONE & CATACOMB LABYRINTH (1600..3160)!
    // =========================================================================
    c.vaulted_chamber(804, s2_bot - 56, 1608, s2_bot + 212, 14, 48, SiteMat::CryptStone, SiteMat::StoneWall);
    // Flood the Grand Cistern basin (`818..1594`, water `404..440` = 36 deep!).
    c.rect(818, s2_bot - 44, 1594, s2_bot - 8, SiteMat::Water, SiteMat::StoneWall);
    c.rect(818, s2_bot - 44, 860, s2_bot, SiteMat::CryptStone, SiteMat::CryptStone);
    c.rect(1552, s2_bot - 44, 1594, s2_bot, SiteMat::CryptStone, SiteMat::CryptStone);
    for px in [1004, 1204, 1404] {
        c.rect(px - 18, s2_bot - 44, px + 18, s2_bot, SiteMat::CryptStone, SiteMat::CryptStone);
        c.classical_column(px, s2_bot, 172, 10, None, true, seed ^ px as u64);
    }
    for ax in [912, 1104, 1304, 1496] {
        c.citadel_arcade_arch(ax, s2_bot, 74, 108, 160, 16, s2_bot + 190, SiteMat::CryptStone, SiteMat::SculptedStone);
    }
    c.platform(860, 986, s2_bot - 4);
    c.platform(1022, 1186, s2_bot - 4);
    c.platform(1222, 1386, s2_bot - 4);
    c.platform(1422, 1552, s2_bot - 4);
    c.rect(1084, s2_bot - 44, 1124, s2_bot - 36, SiteMat::CarvedStone, SiteMat::StoneWall);
    c.spawn(1104, s2_bot - 36, Spawn::Chest);
    c.spawn(920, s2_bot + 184, Spawn::Hanging(HangingKind::Lantern, 78));
    c.spawn(1304, s2_bot + 184, Spawn::Hanging(HangingKind::Lantern, 82));
    c.spawn(1104, s2_bot + 184, Spawn::Hanging(HangingKind::Chain, 92));
    c.spawn(1496, s2_bot + 184, Spawn::Hanging(HangingKind::Chain, 84));
    c.spawn(1104, s2_bot + 6, Spawn::Creature("drowned"));
    c.spawn(1280, s2_bot + 44, Spawn::Creature("gnasher"));
    c.spawn(1304, s2_bot - 24, Spawn::Creature("cave_eel"));
    c.spawn(1460, s2_bot + 6, Spawn::Creature("drowned"));

    // --- THE 3-TIER WINDING CATACOMB & BONE LABYRINTH (`1596..3160`, `y = 448..804`) ---
    // Carve an enclosing 3-tier catacomb block with staggered masonry maze walls,
    // offset vertical shafts, dead-end treasure alcoves, FalseWall shortcuts & cave breaches!
    c.vaulted_chamber(1596, s2_bot - 14, 3160, s2_top + 116, 14, 24, SiteMat::CryptStone, SiteMat::StoneWall);
    // Two horizontal stone deck slabs dividing the 3 labyrinth tiers (`s2_mid = 568`, `s2_top = 688`)!
    c.rect(1610, s2_mid - 10, 3146, s2_mid, SiteMat::CryptStone, SiteMat::CryptStone);
    c.rect(1610, s2_top - 10, 3146, s2_top, SiteMat::CryptStone, SiteMat::CryptStone);

    // Doors connecting Oubliette ↔ Cistern ↔ Catacomb Bottom (`s2_bot = 448`)!
    c.wooden_door(808, s2_bot, SiteMat::StoneWall);
    c.wooden_door(1600, s2_bot, SiteMat::StoneWall);

    // Vertical maze partitions — staggered differently on EACH of the 3 tiers so it's a TRUE maze!
    // Tier Top (`s2_top = 688`): rooms `1610..1980 | 1980..2340 | 2340..2740 | 2740..3146`
    for wx in [1980, 2340, 2740] {
        c.rect(wx, s2_top, wx + 12, s2_top + 104, SiteMat::CryptStone, SiteMat::StoneWall);
    }
    c.wooden_door(1980, s2_top, SiteMat::StoneWall);
    // Wall at 2340 is SOLID on Top (forces you to weave down to Mid & back up — or smash the FalseWall!)
    c.rect_fg(2340, s2_top, 2352, s2_top + 48, SiteMat::FalseWall);
    c.wooden_door(2740, s2_top, SiteMat::StoneWall);

    // Tier Mid (`s2_mid = 568`): rooms `1610..1880 | 1880..2220 | 2220..2560 | 2560..2880 | 2880..3146`
    for wx in [1880, 2220, 2560, 2880] {
        c.rect(wx, s2_mid, wx + 12, s2_top - 10, SiteMat::CryptStone, SiteMat::StoneWall);
    }
    c.wooden_door(1880, s2_mid, SiteMat::StoneWall);
    c.wooden_door(2220, s2_mid, SiteMat::StoneWall);
    c.wooden_door(2560, s2_mid, SiteMat::StoneWall);
    // 2880 on Mid has a door too for looping routes!
    c.wooden_door(2880, s2_mid, SiteMat::StoneWall);

    // Tier Bot (`s2_bot = 448`): rooms `1610..2040 | 2040..2520 (Spider Nest!) | 2520..3146`
    for wx in [2040, 2520] {
        c.rect(wx, s2_bot, wx + 12, s2_mid - 10, SiteMat::CryptStone, SiteMat::StoneWall);
    }
    c.wooden_door(2040, s2_bot, SiteMat::StoneWall);
    c.wooden_door(2520, s2_bot, SiteMat::StoneWall);

    // Weaving offset vertical shafts linking Stratum 1 ↔ Top ↔ Mid ↔ Bot!
    // Down from Provision Vault (`1720`) & Keep Undercroft (`2920`) into Labyrinth Top (`688`)!
    c.rect(1708, s2_top + 100, 1788, s1_e, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(1720, 1776, s2_top, s1_e, 36, SiteMat::StoneWall);
    c.rect(2908, s2_top + 100, 2988, s1_y, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(2920, 2976, s2_top, s1_y, 36, SiteMat::StoneWall);
    // Offset internal labyrinth shafts between Top ↔ Mid ↔ Bot!
    c.stair_shaft_with_headroom(2060, 2116, s2_mid, s2_top, 36, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(2600, 2656, s2_mid, s2_top, 36, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(1760, 1816, s2_bot, s2_mid, 36, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(2320, 2376, s2_bot, s2_mid, 36, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(3020, 3076, s2_bot, s2_mid, 36, SiteMat::StoneWall);

    // Natural cave-ins & atmospheric labyrinth props/encounters!
    c.cave_intrusion(seed ^ 0xF1, 2240, s2_top + 102, 34, 20, SiteMat::Stone);
    c.cave_intrusion(seed ^ 0xF2, 2280, s2_bot + 72, 28, 32, SiteMat::Stone);
    c.cave_intrusion(seed ^ 0xF3, 3144, s2_mid + 52, 24, 34, SiteMat::Stone);

    for nx in [1670, 2160, 2440, 2820] {
        c.bg_niche(nx, s2_top + 14, 14, 48, SiteMat::SculptedStone, SiteMat::Basalt);
        c.bg_niche(nx + 40, s2_mid + 14, 14, 48, SiteMat::SculptedStone, SiteMat::Basalt);
    }
    c.spawn(1656, s2_top, Spawn::Station("stone_urn"));
    c.spawn(2280, s2_top, Spawn::Chest); // Dead-end Top Ossuary treasure!
    c.spawn(2540, s2_top, Spawn::Station("brazier"));
    c.spawn(2840, s2_top, Spawn::Station("armor_stand"));
    c.spawn(1840, s2_top + 96, Spawn::Hanging(HangingKind::Chain, 48));
    c.spawn(2480, s2_top + 96, Spawn::Hanging(HangingKind::Lantern, 42));
    c.spawn(1656, s2_mid, Spawn::Chest); // Dead-end West Mid Reliquary!
    c.spawn(2000, s2_mid, Spawn::Station("crate"));
    c.spawn(2380, s2_mid, Spawn::Station("stone_urn"));
    c.spawn(2720, s2_mid, Spawn::Station("brazier"));
    c.spawn(2160, s2_mid + 96, Spawn::Hanging(HangingKind::Chain, 52));
    c.spawn(2760, s2_mid + 96, Spawn::Hanging(HangingKind::Cage, 54));
    c.spawn(1920, s2_bot, Spawn::Station("barrel"));
    c.spawn(2180, s2_bot, Spawn::Station("stone_urn"));
    c.spawn(2720, s2_bot, Spawn::Station("armor_stand"));
    c.spawn(2820, s2_bot, Spawn::Chest);
    c.spawn(2260, s2_bot + 102, Spawn::Hanging(HangingKind::Chain, 58));

    c.spawn(1860, s2_top, Spawn::Creature("skeleton_mage"));
    c.spawn(2820, s2_top, Spawn::Creature("armored_skeleton"));
    c.spawn(1860, s2_bot, Spawn::Creature("rat_lithe"));
    // Phase hunts through walls within 360 cells. Reserve this stretch of
    // catacombs, including the galleries directly above and below, for it.
    for x in [2292, 2304, 2544, 2556] {
        c.rect_bg(x, s2_bot + 66, x + 5, s2_bot + 98, SiteMat::Cobweb);
    }
    c.spawn(2420, s2_bot, Spawn::Creature("phase_spider"));

    // =========================================================================
    // 11. STRATUM 3 (`y = 64..360`): HALL OF KINGS, COLOSSAL CATHEDRAL TOMB
    //     (FALLEN TEMPLAR) & TWO-TIER ROYAL RELIQUARY VAULT (640..3120)!
    // =========================================================================
    c.vaulted_chamber(640, s3_w - 14, 1368, s3_w + 156, 14, 28, SiteMat::CryptStone, SiteMat::StoneWall);
    c.vaulted_chamber(1356, s3_y - 16, 2328, s3_y + 288, 16, 62, SiteMat::CryptStone, SiteMat::StoneWall);
    c.vaulted_chamber(2316, s3_y - 14, 3120, s3_hi + 148, 14, 28, SiteMat::CryptStone, SiteMat::StoneWall);
    // Two-tier Royal Reliquary upper vaulted gallery (`s3_hi = 192`, `2340..2980`)!
    c.rect(2340, s3_hi - 10, 2980, s3_hi, SiteMat::CryptStone, SiteMat::CryptStone);
    c.stair_shaft_with_headroom(2984, 3040, s3_y, s3_hi, 36, SiteMat::StoneWall);

    // Grand Ceremonial Stepped Descent (`144 → 64`, 10 steps!) from Hall of Kings into Boss Cathedral!
    c.rect(1268, s3_y, 1364, s3_w, SiteMat::CryptStone, SiteMat::CryptStone);
    for step in 0..10 {
        let sx = 1280 + step * 8;
        let top_cut = s3_w - step * 8;
        c.rect_fg(sx, top_cut - 8, 1368, s3_w + 68, SiteMat::Air);
    }
    c.wooden_door(1360, s3_y, SiteMat::StoneWall);
    c.wooden_door(2320, s3_y, SiteMat::StoneWall);

    // TWO DRY stone-sleeved descents into Stratum 3:
    // West: from 552-cell Oubliette Bottom (`700..756`) → Hall of Kings (`144`)!
    c.rect(688, s3_w + 140, 768, s2_bot, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(700, 756, s3_w, s2_bot, 36, SiteMat::StoneWall);
    // East: from Deep Catacomb Labyrinth (`2920..2976`) → Upper Reliquary Gallery (`192`)!
    c.rect(2908, s3_hi + 132, 2988, s2_bot, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(2920, 2976, s3_hi, s2_bot, 36, SiteMat::StoneWall);

    // West Ceremonial Hall of Kings (`656..1268`)!
    for nx in [820, 940, 1060, 1180] {
        c.bg_niche(nx, s3_w + 18, 18, 64, SiteMat::SculptedStone, SiteMat::Obsidian);
    }
    c.eerie_statue(880, s3_w, 2, seed ^ 0xF5);
    c.eerie_statue(1120, s3_w, 0, seed ^ 0xF6);
    c.spawn(672, s3_w, Spawn::Station("brazier"));
    c.spawn(940, s3_w, Spawn::Station("armor_stand"));
    c.spawn(1060, s3_w, Spawn::Station("armor_stand"));
    c.spawn(1000, s3_w, Spawn::Station("stone_urn"));
    c.spawn(1000, s3_w + 140, Spawn::Hanging(HangingKind::Chandelier, 56));
    c.spawn(920, s3_w, Spawn::Creature("armored_skeleton"));
    c.spawn(1040, s3_w + 48, Spawn::Creature("frost_wraith"));

    // Colossal Cathedral Tomb Boss Arena (`1372..2312`, 288 cells tall — Fallen Templar!)
    for px in [1500, 1656, 2024, 2180] {
        c.classical_column(px, s3_y, 240, 11, None, true, seed ^ (px as u64 + 7));
    }
    // Twin elevated viewing balconies (`s3_y + 100 = 164`)!
    c.rect(1372, s3_y + 96, 1528, s3_y + 102, SiteMat::Ashlar, SiteMat::Ashlar);
    c.rect(2152, s3_y + 96, 2312, s3_y + 102, SiteMat::Ashlar, SiteMat::Ashlar);
    c.platform(1528, 1568, s3_y + 48);
    c.platform(1528, 1568, s3_y + 96);
    c.platform(2112, 2152, s3_y + 48);
    c.platform(2112, 2152, s3_y + 96);
    c.rect(1764, s3_y, 1916, s3_y + 8, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.bg_niche(1840, s3_y + 10, 58, 164, SiteMat::SculptedStone, SiteMat::Obsidian);
    c.eerie_statue(1840, s3_y + 8, 2, seed ^ 0xF9);
    for cx_c in [1420, 2260] {
        for dy in 0..24 {
            for dx in -(4 - dy / 6)..=(4 - dy / 6) {
                c.set_bg(cx_c + dx, s3_y + dy, SiteMat::Crystal);
            }
        }
    }
    // THREE cuttable flaming Wheel Chandeliers spanning the boss cathedral!
    c.spawn(1596, s3_y + 264, Spawn::Hanging(HangingKind::Chandelier, 96));
    c.spawn(1840, s3_y + 264, Spawn::Hanging(HangingKind::Chandelier, 108));
    c.spawn(2084, s3_y + 264, Spawn::Hanging(HangingKind::Chandelier, 96));
    c.spawn(1580, s3_y + 48, Spawn::Station("tapestry_gold"));
    c.spawn(2100, s3_y + 48, Spawn::Station("tapestry_gold"));
    c.spawn(1736, s3_y, Spawn::Station("brazier"));
    c.spawn(1944, s3_y, Spawn::Station("brazier"));
    c.spawn(1448, s3_y, Spawn::Station("stone_urn"));
    c.spawn(2232, s3_y, Spawn::Station("stone_urn"));
    c.spawn(1840, s3_y + 12, Spawn::Creature("fallen_templar"));

    // East Two-Tier Royal Reliquary Vault (`2332..3104`)!
    c.spawn(2384, s3_y, Spawn::Station("brazier"));
    c.spawn(2444, s3_y, Spawn::Chest);
    c.spawn(2520, s3_y, Spawn::Station("arcane_altar"));
    c.spawn(2596, s3_y, Spawn::Chest);
    c.spawn(2680, s3_y, Spawn::Station("armor_stand"));
    c.spawn(2760, s3_y, Spawn::Station("weapon_rack"));
    c.spawn(2520, s3_y + 48, Spawn::Station("tapestry_gold"));
    c.spawn(2720, s3_hi, Spawn::Station("brazier"));
    c.spawn(2480, s3_hi, Spawn::Chest);
    c.spawn(2600, s3_hi, Spawn::Station("armor_stand"));
    c.marker(2520, s3_y + 8, SiteMarkerKind::Lore("citadel_vault_edict"));
    c.spawn(2840, s3_y, Spawn::Creature("armored_skeleton"));

    // Organic weathering (collapse kept above the highest spire eave so walkable
    // battlements, sky-bridges, towers, rooftops & doors stay 100% clean!).
    c.weather(
        seed,
        Weather { collapse: 0.12, collapse_y0: y_sp6 + 110, wear: 0.48, erode: 0.28, moss: 0.36, vines: 0.06, glow_vines: true, webs: 0.26, charred: false },
    );
    c.finish(SiteKind::RuinedCitadel, (cx, ground), 0.14, 0.24)
}

// ---------------------------------------------------------------------------
// 4. Ancient Númenórean / Classical Colonnade Ruin (Open Overworld — LOTR/Greek)
//    100% open-air walkable landmark: low stepped stylobate terrace + 4–7 tall
//    background fluted columns (half supporting a fractured background
//    architrave & pediment, others snapped with fallen drums in the grass).
//    Zero solid side walls, zero hidden underground rooms!
// ---------------------------------------------------------------------------

fn build_ancient_colonnade(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let col_n = 4 + (seed % 4) as usize; // 4..=7 columns for wide architectural variety!
    let spacing = 36 + ((seed >> 2) % 10) as i32; // 36..45 cells between columns
    let span = (col_n as i32 - 1) * spacing;
    let w = (span + 132).clamp(240, 410);
    let col_h = 74 + ((seed >> 5) % 30) as i32; // 74..103 cells tall
    let h = col_h + 110;
    let ground = surface(cx);
    let y_floor = 46;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    // Gentle low walkable stepped classical stylobate sunk organically into terrain.
    c.foundation(22, w - 22, y_floor, SiteMat::CarvedStone, surface);
    c.rect(24, y_floor - 3, w - 24, y_floor + 3, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.rect(38, y_floor + 3, w - 38, y_floor + 7, SiteMat::CarvedStone, SiteMat::CarvedStone);
    let deck = y_floor + 7;

    let first_x = (w - span) / 2;
    let intact_n = (2 + ((seed >> 8) as usize % (col_n.saturating_sub(1)).max(1))).min(col_n);
    let flip = (seed >> 11) & 1 == 1;
    let arch_y = deck + col_h;

    for i in 0..col_n {
        let col_x = first_x + i as i32 * spacing;
        let ord = if flip { col_n - 1 - i } else { i };
        if ord < intact_n {
            // Background-only fluted column: monumental silhouette, completely walkable!
            c.classical_column(col_x, deck, col_h, 7, None, true, seed ^ i as u64);
        } else {
            let bh = (20 + (hash(&[seed, i as u64, 0xC01]) % (col_h as u64 - 28).max(12)) as i32).min(col_h - 14);
            // Background-only snapped column stub so nothing blocks walking across the plaza!
            c.classical_column(col_x, deck, col_h, 7, Some(bh), true, seed ^ (i as u64 + 7));
            if (hash(&[seed, i as u64, 0xD71]) % 3) != 0 {
                let dir = if flip { -1 } else { 1 };
                let drum_x = (col_x + dir * 16).clamp(28, w - 28);
                let tilt = if (i & 1) == 0 { 0.24 } else { -0.32 };
                c.fallen_drum(drum_x, deck + 5, 13, 5, tilt);
            }
        }
    }

    // Open-air fractured background entablature & triangular classical pediment
    // (foreground stays Air/Keep so sky shines cleanly through and nothing floats solid).
    let (e0, e1) = if flip {
        (first_x + (col_n - intact_n) as i32 * spacing - 14, first_x + (col_n - 1) as i32 * spacing + 16)
    } else {
        (first_x - 16, first_x + (intact_n - 1) as i32 * spacing + 14)
    };
    c.rect(e0, arch_y, e1, arch_y + 12, SiteMat::Keep, SiteMat::CarvedStone);
    if (seed >> 13) & 1 == 0 {
        let ped_cx = (e0 + e1) / 2;
        let ped_half = ((e1 - e0) / 2).max(12);
        let ped_h = 22 + ((seed >> 15) % 10) as i32;
        for lx in e0..=e1 {
            let d = (lx - ped_cx).abs();
            let ph = (ped_h * (ped_half - d).max(0)) / ped_half;
            for dy in 0..ph {
                c.set_bg(lx, arch_y + 12 + dy, SiteMat::CarvedStone);
            }
        }
    }
    // Optional open-air weathered statue or vigil candle & chest on the plaza!
    if (seed >> 17) & 1 == 0 {
        c.eerie_statue(w / 2, deck, ((seed >> 11) % 3) as u8, seed ^ 0x44);
    } else {
        c.broken_statue(w / 2, deck, 52, seed ^ 0x44);
    }
    if (seed >> 19) % 3 == 0 {
        c.spawn(w / 2 + 24, deck, Spawn::Chest);
    }
    c.spawn(first_x + spacing / 2, deck, Spawn::Prop("candle"));
    c.marker(w / 2, deck + 6, SiteMarkerKind::Lore("ancient_colonnade"));
    c.marker(w / 2, deck + 4, SiteMarkerKind::Shrine);

    c.weather(seed, Weather { collapse: 0.12, collapse_y0: arch_y + 6, wear: 0.34, erode: 0.44, moss: 0.52, vines: 0.08, glow_vines: false, webs: 0.04, charred: false });
    c.finish(SiteKind::AncientColonnade, (cx, ground), 0.20, 0.28)
}

// ---------------------------------------------------------------------------
// 5. Open Triumphal Archway & Wayside Sentinel (Small LOTR Crossroads Ruin)
//    Completely open background stone archway you stride straight through,
//    flanked by weathered sentinel statuary & fallen column drums. No solid
//    walls, no hidden niches!
// ---------------------------------------------------------------------------

fn build_fallen_monolith(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 184 + ((seed % 3) as i32) * 18;
    let arch_h = 62 + ((seed >> 3) % 22) as i32;
    let h = arch_h + 90;
    let ground = surface(cx);
    let y_floor = 38;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    let scx = w / 2;
    let flip = (seed >> 6) & 1 == 1;
    c.foundation(22, w - 22, y_floor, SiteMat::CarvedStone, surface);
    c.rect(24, y_floor - 3, w - 24, y_floor + 4, SiteMat::CarvedStone, SiteMat::CarvedStone);
    let deck = y_floor + 4;

    // Monumental ancient semicircular stone archway rendered strictly in the
    // background (`SiteMat::Keep` in foreground) so the player walks right through!
    let arch_cx = if flip { scx + 18 } else { scx - 18 };
    let arch_hw = 28 + ((seed >> 8) % 8) as i32;
    let cut_r = arch_hw - 10;
    c.rect(arch_cx - arch_hw, deck, arch_cx + arch_hw, deck + arch_h, SiteMat::Keep, SiteMat::CarvedStone);
    // Punch open semicircular sky-lit portal through the background masonry!
    for dx in -cut_r..=cut_r {
        if let Some(top) = Canvas::round_arch_y(dx, cut_r, arch_h - 14) {
            for ly in deck..(deck + top) {
                c.set(arch_cx + dx, ly, SiteMat::Keep, SiteMat::Keep);
            }
        }
    }
    // Weathered classical gable crown above the archway (background only).
    for dx in -(arch_hw + 2)..=(arch_hw + 2) {
        let ph = (15 * (arch_hw + 2 - dx.abs())) / (arch_hw + 2).max(1);
        for dy in 0..ph {
            c.set_bg(arch_cx + dx, deck + arch_h + dy, SiteMat::CarvedStone);
        }
    }
    // Flanking weathered sentinel statue & fallen drum on the opposite side!
    let stat_x = if flip { scx - 36 } else { scx + 36 };
    c.eerie_statue(stat_x, deck, ((seed >> 12) % 3) as u8, seed ^ 0x55);
    c.fallen_drum(scx + if flip { -10 } else { 10 }, deck + 4, 12, 5, if flip { -0.26 } else { 0.26 });

    if hash(&[seed, 0x54, cx as u64]).is_multiple_of(2) {
        c.spawn(arch_cx, deck, Spawn::Chest);
    }
    c.spawn(arch_cx + if flip { -14 } else { 14 }, deck, Spawn::Prop("candle"));
    c.marker(arch_cx, deck + 8, SiteMarkerKind::Shrine);
    c.marker(stat_x, deck + 8, SiteMarkerKind::Lore("fallen_monolith"));

    c.weather(seed, Weather { collapse: 0.22, collapse_y0: deck + arch_h - 12, wear: 0.36, erode: 0.48, moss: 0.52, vines: 0.10, glow_vines: false, webs: 0.04, charred: false });
    c.finish(SiteKind::FallenMonolith, (cx, ground), 0.22, 0.28)
}

// ---------------------------------------------------------------------------
// 6. Open Crowned Rotunda / Hilltop Plinth (Weathertop Open-Air Ruin)
//    Completely open-air hilltop stone drum with slender background columns,
//    a sheared asymmetric broken ring-lintel overhead, and climbable platforms
//    to an open sky-lit lookout chest — ZERO solid enclosing side walls!
// ---------------------------------------------------------------------------

fn build_watchtower(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 216;
    let top_h = 112 + ((seed >> 2) % 44) as i32; // 112..155 cells tall
    let h = top_h + 95;
    let ground = surface(cx);
    let y_floor = 46;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    let tcx = w / 2;
    let deck = y_floor + 6;
    let top_y = deck + top_h;
    c.foundation(tcx - 66, tcx + 66, y_floor, SiteMat::CarvedStone, surface);
    c.rect(tcx - 64, y_floor - 3, tcx + 64, y_floor + 2, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.rect(tcx - 52, y_floor + 2, tcx + 52, deck, SiteMat::CarvedStone, SiteMat::CarvedStone);

    // Open-air ring of towering fluted background columns (ZERO solid side walls!).
    let flip = (seed >> 5) & 1 == 1;
    let cols = [-44, -16, 16, 44];
    for (i, &dx) in cols.iter().enumerate() {
        let d = if flip { -dx } else { dx };
        let broken = if i == 3 { Some((top_h * 58) / 100) } else if i == 2 && (seed >> 7) & 1 == 1 { Some((top_h * 78) / 100) } else { None };
        c.classical_column(tcx + d, deck, top_h, 6, broken, true, seed ^ i as u64);
    }
    // Partial shattered background entablature ring across the standing side!
    let (r0, r1) = if flip { (tcx - 24, tcx + 52) } else { (tcx - 52, tcx + 24) };
    c.rect(r0, top_y, r1, top_y + 12, SiteMat::Keep, SiteMat::CarvedStone);
    c.fallen_drum(tcx + if flip { -68 } else { 68 }, y_floor + 5, 13, 5, -0.28);

    // Open climbable weathered platforms ascending to an exposed sky-lit lookout!
    c.platform(tcx - 34, tcx + 12, deck + 36);
    c.platform(tcx - 10, tcx + 36, deck + 72);
    if top_h >= 125 {
        c.platform(tcx - 32, tcx + 14, deck + 108);
        c.spawn(tcx - 8, deck + 111, Spawn::Chest);
    } else {
        c.spawn(tcx + 12, deck + 75, Spawn::Chest);
    }
    c.spawn(tcx + 12, deck, Spawn::Prop("candle"));
    c.spawn(tcx - 14, deck + 75, Spawn::Creature("skeleton_archer"));
    c.marker(tcx, deck + 4, SiteMarkerKind::Lore("ancient_watchkeep"));

    c.weather(seed, Weather { collapse: 0.18, collapse_y0: top_y - 6, wear: 0.36, erode: 0.44, moss: 0.48, vines: 0.08, glow_vines: false, webs: 0.08, charred: false });
    c.finish(SiteKind::Watchtower, (cx, ground), 0.22, 0.28)
}

// ---------------------------------------------------------------------------
// 7. Open Ruined Aqueduct / Viaduct Span (Númenórean Semicircular Arches)
//    All tall piers & semicircular arches are background masonry so you walk
//    effortlessly beneath the soaring open spans, while the fractured upper
//    causeway deck is walkable if you climb or leap onto it!
// ---------------------------------------------------------------------------

fn build_broken_bridge(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let arches = 2 + (seed % 2) as i32; // 2 or 3 arches
    let span = 84;
    let w = arches * span + 96;
    let h = 156;
    let left_y = surface(cx - w / 2 + 24);
    let right_y = surface(cx + w / 2 - 24);
    let deck_world = left_y.max(right_y) + 46;
    let deck_ly = 98;
    let x0 = cx - w / 2;
    let y0 = deck_world - deck_ly;
    let mut c = Canvas::new(x0, y0, w, h);

    // Tall background stone piers descending to natural ground (walk right past them!).
    for k in 0..=arches {
        let px = 36 + k * span;
        for dx in -11..=11 {
            let lx = px + dx;
            let ground_ly = (surface(x0 + lx) - y0).clamp(4, deck_ly - 8);
            for ly in (ground_ly - 6).max(2)..deck_ly {
                c.set_bg(lx, ly, SiteMat::CarvedStone);
            }
        }
    }
    // Background arch spandrels + walkable upper fractured stone causeway!
    c.rect(22, deck_ly - 22, w - 22, deck_ly - 6, SiteMat::Keep, SiteMat::CarvedStone);
    c.rect(18, deck_ly - 6, w - 18, deck_ly + 3, SiteMat::CarvedStone, SiteMat::CarvedStone);
    for k in 0..arches {
        let acx = 36 + k * span + span / 2;
        for dx in -30i32..=30 {
            let lx = acx + dx;
            let ground_ly = (surface(x0 + lx) - y0).max(4);
            if let Some(top) = Canvas::round_arch_y(dx, 30, 34) {
                for ly in ground_ly..(deck_ly - 34 + top).min(deck_ly - 8) {
                    c.set(lx, ly, SiteMat::Keep, SiteMat::Keep);
                }
            }
        }
    }
    // Dramatic collapsed gap in the upper causeway deck!
    let gap_cx = w / 2 + if (seed >> 4) & 1 == 0 { 0 } else { span / 2 };
    for lx in (gap_cx - 18).max(24)..(gap_cx + 18).min(w - 24) {
        let d = (lx - gap_cx).abs();
        let cut = 18 - d / 2;
        for ly in (deck_ly - cut).max(deck_ly - 18)..=(deck_ly + 8) {
            c.set(lx, ly, SiteMat::Air, SiteMat::Keep);
        }
    }
    let mid_g = (surface(cx) - y0).clamp(6, deck_ly - 24);
    c.fallen_drum(w / 2, mid_g + 4, 14, 5, 0.22);
    c.spawn(36 + span / 2, (surface(x0 + 36 + span / 2) - y0).clamp(8, deck_ly - 20), Spawn::Chest);
    c.spawn(w - 36 - span / 2, (surface(x0 + w - 36 - span / 2) - y0).clamp(8, deck_ly - 20), Spawn::Creature("skeleton"));

    c.weather(seed, Weather { collapse: 0.20, collapse_y0: deck_ly - 4, wear: 0.36, erode: 0.46, moss: 0.50, vines: 0.12, glow_vines: false, webs: 0.06, charred: false });
    c.finish(SiteKind::BrokenBridge, (cx, deck_world), 0.20, 0.26)
}

// ---------------------------------------------------------------------------
// 7b. Sunken Amphitheater / Stepped Agora (Open-Air Classical Plaza Ruin)
//     Broad stepped ancient stone tiers, flanking broken fluted columns in
//     background, central mossy altar plinth with shattered obelisk & vigil!
// ---------------------------------------------------------------------------

fn build_sunken_amphitheater(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 310 + ((seed % 3) as i32) * 24;
    let h = 175;
    let ground = surface(cx);
    let y_floor = 46;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    let scx = w / 2;
    c.foundation(24, w - 24, y_floor, SiteMat::CarvedStone, surface);
    // Low stepped amphitheater seating tiers rising gently on left & right (100% walkable!).
    c.rect(24, y_floor - 3, w - 24, y_floor + 3, SiteMat::CarvedStone, SiteMat::CarvedStone);
    let tiers = [(28, 80, 4), (28, 56, 8), (w - 80, w - 28, 4), (w - 56, w - 28, 8)];
    for &(tx0, tx1, th) in &tiers {
        c.rect(tx0, y_floor + 3, tx1, y_floor + 3 + th, SiteMat::CarvedStone, SiteMat::CarvedStone);
    }
    let deck = y_floor + 3;

    // Central raised mossy altar dais + fractured obelisk spire in background!
    c.rect(scx - 24, deck, scx + 24, deck + 5, SiteMat::CarvedStone, SiteMat::CarvedStone);
    let ob_h = 54 + ((seed >> 4) % 24) as i32;
    for ly in (deck + 5)..(deck + 5 + ob_h) {
        let t = (ly - (deck + 5)) as f32 / ob_h as f32;
        let hw = (7.5 - t * 3.5).round() as i32;
        for dx in -hw..=hw {
            c.set_bg(scx + dx, ly, SiteMat::CarvedStone);
        }
    }
    // Flanking background fluted columns (one broken low, one standing tall).
    let flip = (seed >> 7) & 1 == 1;
    let left_col = scx - 76;
    let right_col = scx + 76;
    c.classical_column(left_col, deck + 4, 78, 7, if flip { Some(38) } else { None }, true, seed ^ 0xA1);
    c.classical_column(right_col, deck + 4, 78, 7, if flip { None } else { Some(44) }, true, seed ^ 0xA2);
    c.fallen_drum(scx + if flip { -44 } else { 44 }, deck + 4, 13, 5, 0.25);

    c.spawn(scx - 12, deck + 5, Spawn::Prop("candle"));
    c.spawn(scx + 12, deck + 5, Spawn::Prop("candle"));
    if (seed >> 9) & 1 == 0 {
        c.spawn(scx, deck + 5, Spawn::Chest);
    } else {
        c.eerie_statue(scx + if flip { 44 } else { -44 }, deck, ((seed >> 13) % 3) as u8, seed ^ 0xA9);
    }
    c.marker(scx, deck + 8, SiteMarkerKind::Shrine);
    c.marker(scx, deck + 8, SiteMarkerKind::Lore("ancient_amphitheater"));

    c.weather(seed, Weather { collapse: 0.16, collapse_y0: deck + 44, wear: 0.36, erode: 0.46, moss: 0.56, vines: 0.08, glow_vines: false, webs: 0.03, charred: false });
    c.finish(SiteKind::AncientColonnade, (cx, ground), 0.20, 0.28)
}

// ---------------------------------------------------------------------------
// 7c. Standing Stones / Monolith Ring (Open-Air Ancient Megalith Circle)
//     3–5 towering carved pale monoliths in the background (varied heights,
//     one snapped diagonally with a fallen stone slab beside it) over a mossy
//     stone terrace — stark open silhouette against sky & sunset!
// ---------------------------------------------------------------------------

fn build_standing_stones(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let n = 3 + (seed % 3) as usize; // 3..=5 monoliths
    let w = 210 + (n as i32 - 3) * 38;
    let h = 175;
    let ground = surface(cx);
    let y_floor = 42;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    let scx = w / 2;
    c.foundation(28, w - 28, y_floor, SiteMat::CarvedStone, surface);
    c.rect(32, y_floor - 2, w - 32, y_floor + 3, SiteMat::CarvedStone, SiteMat::CarvedStone);
    let deck = y_floor + 3;

    let span = w - 88;
    for i in 0..n {
        let mx = 44 + (i as i32 * span) / (n as i32 - 1).max(1);
        let h_m = 48 + (hash(&[seed, i as u64, 0x570E]) % 46) as i32; // 48..93 tall
        let snapped = i == (seed as usize % n);
        let actual_h = if snapped { h_m / 2 } else { h_m };
        let lean = ((hash(&[seed, i as u64, 0x1E4]) % 3) as i32 - 1) as f32 * 0.08;
        for dy in 0..actual_h {
            let t = dy as f32 / h_m as f32;
            let hw = (8.0 - t * 3.0).round() as i32;
            let shift = (dy as f32 * lean).round() as i32;
            for dx in -hw..=hw {
                // Slight diagonal fracture cut on the snapped monolith!
                if snapped && dy > actual_h - 6 && dx + (dy - (actual_h - 6)) > 2 {
                    continue;
                }
                c.set_bg(mx + shift + dx, deck + dy, SiteMat::CarvedStone);
            }
        }
        if snapped {
            c.fallen_drum((mx + 18).clamp(32, w - 32), deck + 4, 15, 5, 0.22);
        }
    }
    // Mossy central offering stone + candle (and occasional open-air relic chest).
    c.rect(scx - 10, deck, scx + 10, deck + 5, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.spawn(scx, deck + 5, Spawn::Prop("candle"));
    if (seed >> 11) % 3 == 0 {
        c.spawn(scx + 18, deck, Spawn::Chest);
    }
    c.marker(scx, deck + 8, SiteMarkerKind::Shrine);
    c.marker(scx, deck + 8, SiteMarkerKind::Lore("standing_stones"));

    c.weather(seed, Weather { collapse: 0.14, collapse_y0: deck + 46, wear: 0.42, erode: 0.52, moss: 0.58, vines: 0.06, glow_vines: false, webs: 0.02, charred: false });
    c.finish(SiteKind::FallenMonolith, (cx, ground), 0.24, 0.30)
}

// ---------------------------------------------------------------------------
// 8. Subterranean Sunken Númenórean Colonnade (Moria × Drowned Greek Temple!)
//    ~560 × 295 cells deep in Caverns: towering fluted stone columns rising
//    into pitch-dark vaults, jagged cavern rock & glowing vines smashing
//    through collapsed arches, drowned lower sanctuary with submerged fallen
//    column drums, spacious combat causeways, illusory treasure alcove.
// ---------------------------------------------------------------------------

fn build_sunken_colonnade(seed: u64, cx: i32, cy: i32) -> Site {
    let w = 564;
    let h = 296;
    let x0 = cx - w / 2;
    let y0 = cy - h / 2;
    let mut c = Canvas::new(x0, y0, w, h);

    let vcx = w / 2;
    let basin_floor = 28;
    let water_level = 76;
    let walkway_y = 98;
    let vault_top = h - 20;

    // Vast dark ancient vaulted stone hall (512 wide × 238 tall interior!).
    c.vaulted_chamber(16, 16, w - 16, vault_top, 14, 40, SiteMat::CarvedStone, SiteMat::StoneWall);

    // Six towering fluted classical columns spanning the subterranean temple!
    for (i, &px) in [88, 162, 236, 328, 402, 476].iter().enumerate() {
        let broken = if i == 2 { Some(148) } else { None };
        c.classical_column(px, basin_floor, vault_top - basin_floor - 16, 9, broken, true, seed ^ i as u64);
    }
    // Fallen submerged column drum resting on the drowned sanctuary floor!
    c.fallen_drum(258, basin_floor + 10, 22, 8, 0.18);
    c.fallen_drum(360, basin_floor + 8, 18, 7, -0.25);

    // Refracting crystal lancets & weathered rose oculus high in the dark nave.
    c.lancet_window(125, walkway_y + 28, 10, 76, SiteMat::CarvedStone, SiteMat::Crystal);
    c.lancet_window(439, walkway_y + 28, 10, 76, SiteMat::CarvedStone, SiteMat::Crystal);
    c.rose_window(vcx, vault_top - 48, 22, SiteMat::CarvedStone, SiteMat::StainedGlass);

    // Natural cavern rock & rubble smashing through the ancient vault ceiling & side!
    c.cave_intrusion(seed ^ 0x91, 220, vault_top - 10, 44, 24, SiteMat::Stone);
    c.cave_intrusion(seed ^ 0x92, 410, vault_top - 8, 36, 20, SiteMat::Stone);

    // Drowned lower basin + cracked drain plug on west retaining wall.
    for ly in basin_floor..water_level {
        for lx in 48..(w - 48) {
            if c.get_fg(lx, ly) == SiteMat::Air {
                c.set_fg(lx, ly, SiteMat::Water);
            }
        }
    }
    c.rect(30, basin_floor, 48, walkway_y, SiteMat::CarvedStone, SiteMat::StoneWall);
    c.rect(w - 48, basin_floor, w - 30, walkway_y, SiteMat::CarvedStone, SiteMat::StoneWall);
    c.rect_fg(34, basin_floor + 6, 48, basin_floor + 28, SiteMat::CrackedAshlar);

    // Spacious fractured causeway & upper combat balconies.
    c.rect(30, walkway_y - 7, 154, walkway_y, SiteMat::CarvedStone, SiteMat::StoneWall);
    c.rect(w - 154, walkway_y - 7, w - 30, walkway_y, SiteMat::CarvedStone, SiteMat::StoneWall);
    c.platform(154, w - 154, walkway_y - 4);
    c.platform(84, 208, walkway_y + 62);
    c.platform(w - 208, w - 84, walkway_y + 62);

    // Tall classical arched openings on left & right walls into surrounding caverns.
    c.round_arch_cut(20, walkway_y, 14, 42, SiteMat::StoneWall);
    c.round_arch_cut(w - 20, walkway_y, 14, 42, SiteMat::StoneWall);

    // Secret hidden reliquary behind `FalseAshlar` in the upper-right wing.
    c.rect(w - 76, walkway_y + 62, w - 30, walkway_y + 120, SiteMat::Air, SiteMat::StoneWall);
    c.rect_fg(w - 82, walkway_y + 62, w - 72, walkway_y + 120, SiteMat::FalseAshlar);
    c.spawn(w - 52, walkway_y + 64, Spawn::Chest);

    // Guardians, scarce lonely light & drowned treasure.
    c.spawn(vcx, basin_floor + 4, Spawn::Chest);
    c.spawn(vcx - 90, basin_floor + 6, Spawn::Creature("drowned"));
    c.spawn(vcx + 90, basin_floor + 6, Spawn::Creature("drowned"));
    c.spawn(vcx, walkway_y + 2, Spawn::Creature("fallen_templar"));
    c.spawn(130, walkway_y + 66, Spawn::Creature("skeleton_mage"));
    c.spawn(w - 130, walkway_y + 66, Spawn::Creature("skeleton_archer"));
    c.spawn(72, walkway_y, Spawn::Prop("candle"));
    c.spawn(w - 72, walkway_y, Spawn::Prop("candle"));
    c.marker(vcx, walkway_y + 4, SiteMarkerKind::Puzzle("flooded_cistern"));
    c.marker(vcx, basin_floor + 8, SiteMarkerKind::Lore("sunken_colonnade"));

    c.weather(seed, Weather { collapse: 0.0, collapse_y0: h, wear: 0.34, erode: 0.44, moss: 0.42, vines: 0.09, glow_vines: true, webs: 0.25, charred: false });
    c.finish(SiteKind::SunkenColonnade, (cx, cy), 0.18, 0.30)
}

// ---------------------------------------------------------------------------
// World Placement Planner
// ---------------------------------------------------------------------------

pub struct PlanCtx<'a> {
    pub seed: u64,
    pub width: i32,
    pub ocean_w: i32,
    pub mid: i32,
    pub plain: (i32, i32),
    pub start: (i32, i32),
    pub surface: &'a [i32],
    pub water: &'a [i32],
    pub biomes: &'a [Biome],
    pub band_floors: [i32; 7],
    pub scale: Scale,
    pub taken_x: &'a dyn Fn(i32, i32) -> bool,
    pub near_sea: &'a dyn Fn(i32, i32, i32, i32) -> bool,
}

/// Phase 1: Plan the flagship hero sites (`Sanctuary`, `HauntedMansion`, `Undertower`)
/// BEFORE legacy crypts so the 2,560-wide Haunted Manor always gets prime moody ground
/// even on `small` worlds!
pub fn plan_heroes(ctx: &PlanCtx<'_>) -> Vec<Site> {
    let mut rng = Rng::seeded(&[ctx.seed, 0x517E_91A4]);
    let pick_i32 = |r: &mut Rng, lo: i32, hi: i32| lo + (r.next_u32() % (hi - lo).max(1) as u32) as i32;
    let mut out: Vec<Site> = Vec::new();
    let at = |x: i32| ctx.surface[x.clamp(0, ctx.width - 1) as usize];
    let dry = |x0: i32, x1: i32| {
        let a = x0.clamp(0, ctx.width - 1) as usize;
        let b = x1.clamp(0, ctx.width - 1) as usize;
        (a..=b).step_by(8).all(|i| ctx.water[i] == 0 && ctx.biomes[i] != Biome::Ocean)
    };
    let flat_enough = |cx: i32, half: i32, max_slope: i32| {
        let y0 = at(cx);
        (cx - half..=cx + half).step_by(16).all(|x| (at(x) - y0).abs() <= max_slope)
    };
    let clear = |cx: i32, half: i32, ocean_pad: i32, list: &[Site]| {
        cx - half > ctx.ocean_w + ocean_pad
            && cx + half < ctx.width - ctx.ocean_w - ocean_pad
            && !(ctx.taken_x)(cx, half + 20)
            && !list.iter().any(|s| s.kind != SiteKind::SunkenColonnade && cx + half + 120 > s.x0 && cx - half - 120 < s.x0 + s.w)
    };

    // 1. Start Valley Sanctuary (Ruined Hearth-Chapel just past the starter tree groves).
    let sanc_x = [480, -480, 620, -620, 760, -760]
        .into_iter()
        .map(|d| (ctx.mid + d).clamp(ctx.plain.0 + 190, ctx.plain.1 - 190))
        .find(|&x| dry(x - 170, x + 170) && flat_enough(x, 155, 26))
        .unwrap_or((ctx.mid + 480).clamp(ctx.plain.0 + 190, ctx.plain.1 - 190));
    out.push(build_sanctuary(ctx.seed ^ 0x101, sanc_x, &at));

    // 2. Sprawling Haunted Manors (2,560×1,280 mega-dungeons with foreboding
    //    courtyard + 4 deep weaving subterranean strata!). Placed BEFORE
    //    Undertower & crypts so small/medium/large worlds ALL reliably host one!
    let mansion_target = (ctx.scale.count * 1.4).round().clamp(1.0, 3.0) as usize;
    let mut mansions = 0;
    let margin_m = 1320;
    if ctx.width - 2 * (ctx.ocean_w + margin_m) > 300 {
        for _ in 0..mansion_target * 260 {
            if mansions >= mansion_target {
                break;
            }
            let x = pick_i32(&mut rng, ctx.ocean_w + margin_m, ctx.width - ctx.ocean_w - margin_m);
            if (x - ctx.mid).abs() < 1800 {
                continue;
            }
            let b = ctx.biomes[x as usize];
            if !matches!(b, Biome::Forest | Biome::DeepForest | Biome::Swamp | Biome::Plains) {
                continue;
            }
            if dry(x - 1260, x + 1260) && flat_enough(x, 1200, 150) && clear(x, 1280, 200, &out) {
                out.push(build_haunted_mansion(ctx.seed ^ hash(&[0x303, mansions as u64]), x, &at));
                mansions += 1;
            }
        }
        if mansions == 0 {
            for x in (ctx.ocean_w + margin_m..ctx.width - ctx.ocean_w - margin_m).step_by(64) {
                if (x - ctx.mid).abs() < 1200 {
                    continue;
                }
                let b = ctx.biomes[x as usize];
                if matches!(b, Biome::Ocean | Biome::Mountains) {
                    continue;
                }
                if dry(x - 900, x + 900) && flat_enough(x, 1100, 240) && clear(x, 1260, 40, &out) {
                    out.push(build_haunted_mansion(ctx.seed ^ 0x303, x, &at));
                    mansions += 1;
                    break;
                }
            }
        }
        if mansions == 0 {
            for x in (ctx.ocean_w + margin_m..ctx.width - ctx.ocean_w - margin_m).step_by(64) {
                if (x - ctx.mid).abs() < 1100 || ctx.biomes[x as usize] == Biome::Ocean {
                    continue;
                }
                if clear(x, 1280, 40, &out) && flat_enough(x, 1000, 300) && ctx.water[x as usize] == 0 {
                    out.push(build_haunted_mansion(ctx.seed ^ 0x303, x, &at));
                    break;
                }
            }
        }
    }

    // 2b. Colossal Ruined Citadels (3,840×2,400 Stormveil-style 4-tier Gothic
    //     hilltop mega-fortresses with 4 towering spires, twin sky-bridges,
    //     labyrinthine Inner Keep, 552-cell Oubliette Pit & 3-tier Catacomb Maze!).
    //     Placed in Medium and Large worlds (Small worlds are too shallow vertically
    //     for a +1,344-tall fortress and would crowd out crypts and sky islands).
    let citadel_target = if ctx.width >= 20_000 { (ctx.scale.count * 1.2).round().clamp(1.0, 2.0) as usize } else { 0 };
    let mut citadels = 0;
    let margin_c = 1940;
    let manor_side = out.iter().find(|s| s.kind == SiteKind::HauntedMansion).map(|s| (s.anchor.0 - ctx.mid).signum());
    if citadel_target > 0 && ctx.width - 2 * (ctx.ocean_w + margin_c) > 200 {
        for pass in 0..2 {
            for _ in 0..citadel_target * 260 {
                if citadels >= citadel_target {
                    break;
                }
                let x = pick_i32(&mut rng, ctx.ocean_w + margin_c, ctx.width - ctx.ocean_w - margin_c);
                if (x - ctx.mid).abs() < 2200 {
                    continue;
                }
                // On pass 0, prefer the opposite side of spawn from the Haunted Manor.
                if pass == 0 && manor_side.is_some_and(|ms| ms != 0 && (x - ctx.mid).signum() == ms) {
                    continue;
                }
                let b = ctx.biomes[x as usize];
                if !matches!(b, Biome::Plains | Biome::Forest | Biome::DeepForest | Biome::Tundra | Biome::Mountains) {
                    continue;
                }
                if dry(x - 1860, x + 1860) && flat_enough(x, 1800, 220) && clear(x, 1920, 140, &out) {
                    out.push(build_ruined_citadel(ctx.seed ^ hash(&[0x317, citadels as u64]), x, &at));
                    citadels += 1;
                }
            }
        }
        if citadels == 0 {
            for x in (ctx.ocean_w + margin_c..ctx.width - ctx.ocean_w - margin_c).step_by(64) {
                if (x - ctx.mid).abs() < 1600 {
                    continue;
                }
                if ctx.biomes[x as usize] == Biome::Ocean {
                    continue;
                }
                if dry(x - 1400, x + 1400) && flat_enough(x, 1600, 300) && clear(x, 1920, 40, &out) {
                    out.push(build_ruined_citadel(ctx.seed ^ 0x317, x, &at));
                    citadels += 1;
                    break;
                }
            }
        }
        // Final guaranteed placement for small worlds where lakes break up long
        // flat runs: always respects `clear` (never overlaps legacy castles/chasms!).
        if citadels == 0 {
            for x in (ctx.ocean_w + margin_c..ctx.width - ctx.ocean_w - margin_c).step_by(64) {
                if (x - ctx.mid).abs() < 900 || ctx.biomes[x as usize] == Biome::Ocean {
                    continue;
                }
                if clear(x, 1920, 0, &out) && flat_enough(x, 1400, 420) && ctx.water[x as usize] == 0 {
                    out.push(build_ruined_citadel(ctx.seed ^ 0x317, x, &at));
                    break;
                }
            }
        }
    }

    // 3. The Undertower (looming Sealed Spire Base at the Dark-Wood rim of the start valley).
    let tower_candidates = [ctx.start.0 - 220, ctx.start.1 + 220, ctx.mid - 1450, ctx.mid + 1450];
    let mut tower_x = None;
    for base_x in tower_candidates {
        for off in [0, -180, 180, -360, 360, -540, 540] {
            let x = base_x + off;
            if dry(x - 220, x + 220) && flat_enough(x, 190, 52) && clear(x, 220, 240, &out) {
                tower_x = Some(x);
                break;
            }
        }
        if tower_x.is_some() {
            break;
        }
    }
    if let Some(x) = tower_x {
        out.push(build_undertower(ctx.seed ^ 0x202, x, &at));
    }
    out
}

/// Phase 2: Scatter Ancient Overworld Númenórean Ruins & Subterranean Sunken Colonnades
/// around the already-placed hero sites and legacy crypts/castles.
pub fn plan_ruins(ctx: &PlanCtx<'_>, mut out: Vec<Site>) -> Sites {
    let mut rng = Rng::seeded(&[ctx.seed, 0x517E_91A5]);
    let pick_i32 = |r: &mut Rng, lo: i32, hi: i32| lo + (r.next_u32() % (hi - lo).max(1) as u32) as i32;
    let at = |x: i32| ctx.surface[x.clamp(0, ctx.width - 1) as usize];
    let dry = |x0: i32, x1: i32| {
        let a = x0.clamp(0, ctx.width - 1) as usize;
        let b = x1.clamp(0, ctx.width - 1) as usize;
        (a..=b).step_by(8).all(|i| ctx.water[i] == 0 && ctx.biomes[i] != Biome::Ocean)
    };
    let flat_enough = |cx: i32, half: i32, max_slope: i32| {
        let y0 = at(cx);
        (cx - half..=cx + half).step_by(16).all(|x| (at(x) - y0).abs() <= max_slope)
    };
    let clear = |cx: i32, half: i32, list: &[Site]| {
        cx - half > ctx.ocean_w + 300
            && cx + half < ctx.width - ctx.ocean_w - 300
            && !(ctx.taken_x)(cx, half + 20)
            && !list.iter().any(|s| s.kind != SiteKind::SunkenColonnade && cx + half + 120 > s.x0 && cx - half - 120 < s.x0 + s.w)
    };

    // 4. Open-Air Ancient Overworld Ruins (6 distinct Númenórean/classical archetypes:
    //    Shattered Colonnades, Triumphal Archways, Open Crowned Rotundas, Ruined
    //    Aqueducts, Sunken Amphitheaters, Standing Stone Circles) — 100% open & walkable!
    let ruin_target = (ctx.scale.count * 18.0).round().clamp(10.0, 62.0) as usize;
    let mut ruins = 0;
    for _ in 0..ruin_target * 55 {
        if ruins >= ruin_target {
            break;
        }
        let x = pick_i32(&mut rng, ctx.ocean_w + 450, ctx.width - ctx.ocean_w - 450);
        if (x - ctx.mid).abs() < 520 {
            continue;
        }
        let b = ctx.biomes[x as usize];
        if b == Biome::Ocean {
            continue;
        }
        let s = hash(&[ctx.seed, 0x404, ruins as u64]);
        let pick = (ruins + (s as usize % 3)) % 6;
        match pick {
            0 if !matches!(b, Biome::Mountains | Biome::Tundra) && dry(x - 195, x + 195) && flat_enough(x, 170, 44) && clear(x, 200, &out) => {
                out.push(build_ancient_colonnade(s, x, &at));
                ruins += 1;
            }
            1 if dry(x - 110, x + 110) && flat_enough(x, 95, 34) && clear(x, 115, &out) => {
                out.push(build_fallen_monolith(s, x, &at));
                ruins += 1;
            }
            2 if dry(x - 115, x + 115) && flat_enough(x, 100, 42) && clear(x, 120, &out) => {
                out.push(build_watchtower(s, x, &at));
                ruins += 1;
            }
            3 if !matches!(b, Biome::Mountains | Biome::Tundra) && dry(x - 175, x + 175) && flat_enough(x, 155, 52) && clear(x, 180, &out) => {
                out.push(build_broken_bridge(s, x, &at));
                ruins += 1;
            }
            4 if !matches!(b, Biome::Mountains | Biome::Tundra) && dry(x - 180, x + 180) && flat_enough(x, 160, 42) && clear(x, 185, &out) => {
                out.push(build_sunken_amphitheater(s, x, &at));
                ruins += 1;
            }
            5 if dry(x - 140, x + 140) && flat_enough(x, 120, 40) && clear(x, 145, &out) => {
                out.push(build_standing_stones(s, x, &at));
                ruins += 1;
            }
            _ => {}
        }
    }

    // 5. Vast Subterranean Sunken Númenórean Colonnades (deep in Band::Caverns).
    let cav_lo = ctx.band_floors[Band::Caverns as usize] + 260;
    let cav_hi = ctx.band_floors[Band::Underground as usize] - 280;
    if cav_hi > cav_lo + 180 {
        let vault_target = (ctx.scale.count * 2.2).round().clamp(1.0, 6.0) as usize;
        let mut vaults = 0;
        for _ in 0..vault_target * 45 {
            if vaults >= vault_target {
                break;
            }
            let x = pick_i32(&mut rng, ctx.ocean_w + 900, ctx.width - ctx.ocean_w - 900);
            let y = pick_i32(&mut rng, cav_lo, cav_hi);
            let far = !out.iter().filter(|s| s.kind == SiteKind::SunkenColonnade).any(|s| (s.anchor.0 - x).abs() < 1100);
            if far && !(ctx.near_sea)(x, y, 290, 160) {
                out.push(build_sunken_colonnade(ctx.seed ^ hash(&[0x505, vaults as u64]), x, y));
                vaults += 1;
            }
        }
    }

    Sites::new(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Verifies that every single `SiteMat::Door` leaf in a site opens into
    /// clear, walkable space (at least 12×44 cells free of solid blocks) on BOTH
    /// its west and east sides — catching any door accidentally bricked over!
    fn assert_every_door_is_passable_on_both_sides(site: &Site, label: &str) {
        let mut door_count = 0usize;
        let mut by = 0;
        while by + 48 <= site.h {
            let mut bx = 16;
            while bx + 24 <= site.w {
                let is_door_leaf = (0..8).all(|dx| site.fg[by as usize * site.w as usize + (bx + dx) as usize] == SiteMat::Door)
                    && (by == 0 || site.fg[(by - 1) as usize * site.w as usize + bx as usize] != SiteMat::Door);
                if is_door_leaf {
                    door_count += 1;
                    for (side, x_range) in [("west", (bx - 12)..bx), ("east", (bx + 8)..(bx + 20))] {
                        for ly in by..(by + 44) {
                            for lx in x_range.clone() {
                                let fg = site.fg[ly as usize * site.w as usize + lx as usize];
                                assert!(
                                    !fg.is_solid() || fg == SiteMat::Door,
                                    "{label}: door at ({bx},{by}) is blocked on its {side} side by {fg:?} at ({lx},{ly})!"
                                );
                            }
                        }
                    }
                    bx += 8;
                } else {
                    bx += 1;
                }
            }
            by += 1;
        }
        assert!(door_count > 0, "{label}: expected at least one door");
    }

    #[test]
    fn background_shafts_share_the_buildable_wall_without_changing_solid_columns() {
        let mut c = Canvas::new(0, 0, 96, 96);
        c.classical_column(24, 0, 84, 9, None, true, 1);
        c.classical_column(72, 0, 84, 9, None, false, 1);
        assert_eq!(c.get_bg(24, 42), SiteMat::FlutedWall);
        assert_eq!(c.get_fg(24, 42), SiteMat::Keep);
        assert_eq!(c.get_fg(72, 42), SiteMat::FlutedColumn);
        assert!(c.get_fg(72, 42).is_solid());
    }

    #[test]
    fn keep_and_manor_encounters_have_room_to_breathe() {
        for seed in 1..=4 {
            let castle = build_ruined_citadel(seed, 4096, &|_| 4608);
            let manor = build_haunted_mansion(seed, 4096, &|_| 4608);
            let creatures = |site: &Site| site.spawns.iter().filter_map(|&(x, y, spawn)| match spawn {
                Spawn::Creature(kind) => Some((x - site.x0, y - site.y0, kind)),
                _ => None,
            }).collect::<Vec<_>>();
            let guards = creatures(&castle);
            let spiders: Vec<_> = guards.iter().filter(|g| g.2 == "phase_spider").collect();
            assert_eq!(spiders.len(), 1);
            let &(x, y, _) = spiders[0];
            assert!(y < 1024);
            // Phase::HUNT is 360 cells and ignores intervening floors.
            for &(u, v, kind) in &guards {
                if kind != "phase_spider" {
                    assert!((x-u).pow(2) + (y-v).pow(2) > 360 * 360, "{kind} inside phase hunt");
                }
            }
            let hall = guards.iter().filter(|(x,y,_)| (1360..2048).contains(x) && (1152..1512).contains(y));
            assert_eq!(hall.map(|g| g.2).collect::<Vec<_>>(), ["dread_knight"]);
            let residents = creatures(&manor);
            let haulage = residents.iter().filter(|(x, y, _)| (992..1688).contains(x) && *y < 230);
            assert_eq!(haulage.map(|g| g.2).collect::<Vec<_>>(), ["armored_skeleton"]);
            let fg = |x, y| manor.cell_at(manor.x0 + x, manor.y0 + y).unwrap().0;
            for x in 1240..1368 {
                assert!(fg(x, 25).is_solid());
                assert_eq!(fg(x, 26), SiteMat::Water);
                assert_eq!(fg(x, 47), SiteMat::Air);
            }
            for y in 26..47 {
                assert!(fg(1239, y).is_solid() && fg(1368, y).is_solid());
            }
            assert!(!residents.iter().any(|(x,y,_)| (1080..1296).contains(x) && (1024..1312).contains(y)));
            assert_eq!(residents.iter().filter(|(x,y,_)| (1448..1784).contains(x) && (1192..1344).contains(y)).count(), 1);
        }
    }

    /// Coarse 8×8-block player reachability BFS: verifies that a 16×40 player
    /// (walking, opening wooden doors, climbing platforms/stairs, jumping up
    /// to 56 cells = 7 blocks) starting outside the West Courtyard can enter
    /// the Haunted Manor and reach EVERY main room, upper floor, AND all 4
    /// subterranean dungeon strata down to the Dread Cathedral WITHOUT mining!
    #[test]
    fn haunted_manor_is_enterable_and_fully_reachable_without_mining() {
        // Run the traversal against both plans, after weathering.
        for variant in [0, 1] {
            let seed = (1..64).find(|&seed| hash(&[seed, 0xA21]) & 1 == variant).unwrap();
            let site = build_haunted_mansion(seed, 4096, &|_| 4608);
            check_haunted_manor(&site);
        }
    }

    fn check_haunted_manor(site: &Site) {
        assert_every_door_is_passable_on_both_sides(site, "Haunted Manor");
        let bw = (site.w / 8) as usize;
        let bh = (site.h / 8) as usize;

        // A block is passable if it has no solid wall (doors & platforms are passable!).
        let blocking = |bx: usize, by: usize| -> bool {
            for dy in 0..8 {
                for dx in 0..8 {
                    let fg = site.fg[(by * 8 + dy) * site.w as usize + (bx * 8 + dx)];
                    if fg.is_solid() && fg != SiteMat::Door {
                        return true;
                    }
                }
            }
            false
        };
        let standable = |bx: usize, by: usize| -> bool {
            if by == 0 {
                return true;
            }
            for dy in 0..8 {
                for dx in 0..8 {
                    let fg = site.fg[((by - 1) * 8 + dy) * site.w as usize + (bx * 8 + dx)];
                    if (fg.is_solid() && fg != SiteMat::Door) || fg == SiteMat::Platform {
                        return true;
                    }
                }
            }
            false
        };
        // Player fits in 2 blocks wide × 5 blocks tall (16×40 cells).
        let fits = |bx: usize, by: usize| -> bool {
            if bx + 1 >= bw || by + 4 >= bh {
                return false;
            }
            (0..5).all(|dy| !blocking(bx, by + dy) && !blocking(bx + 1, by + dy))
        };

        let start = (6usize, (1024 / 8) as usize); // Outside west courtyard gate!
        assert!(fits(start.0, start.1), "start spot outside courtyard gate must be clear");
        let mut seen = vec![false; bw * bh];
        let mut q = VecDeque::new();
        seen[start.1 * bw + start.0] = true;
        q.push_back(start);

        while let Some((bx, by)) = q.pop_front() {
            let mut try_push = |nx: usize, ny: usize| {
                if nx < bw && ny < bh && !seen[ny * bw + nx] && fits(nx, ny) {
                    seen[ny * bw + nx] = true;
                    q.push_back((nx, ny));
                }
            };
            // Walk left/right (including 1-block step-up onto stairs/curbs).
            for dx in [-1i32, 1] {
                let nx = bx as i32 + dx;
                if nx >= 0 && (nx as usize) < bw {
                    try_push(nx as usize, by);
                    if by + 1 < bh {
                        try_push(nx as usize, by + 1);
                    }
                }
            }
            // Drop down through air or one-way platforms.
            if by > 0 {
                try_push(bx, by - 1);
            }
            // Jump up up to 7 blocks (56 cells) when standing on a floor/platform.
            if standable(bx, by) {
                for jump in 1..=7 {
                    if by + jump < bh && fits(bx, by + jump) {
                        try_push(bx, by + jump);
                    } else {
                        break;
                    }
                }
            }
        }

        let checkpoints = [
            ("Gatehouse Vestibule", 620, 1024),
            ("West Portrait Hallway", 800, 1024),
            ("Parlor Mezzanine", 820, 1108),
            ("Grand Dark Foyer", 1180, 1024),
            ("Butler's Compression Passage", 1372, 1024),
            ("Banquet Hall", 1600, 1024),
            ("Servants' Pantry", 1850, 1024),
            ("East Conservatory", 2120, 1024),
            ("Floor 2 Bedchamber 1", 780, 1192),
            ("Floor 2 Bedchamber 2", 950, 1192),
            ("Floor 2 Gallery Vestibule", 1372, 1192),
            ("Floor 2 Library", 1600, 1192),
            ("Bell Spire Belfry", 620, 1368),
            ("Stratum 1 Wine Cellar", 1820, 856),
            ("Stratum 1 Guard Corridor", 1300, 856),
            ("Stratum 1 Prison Cells", 640, 856),
            ("Stratum 1 Alchemy Wing", 2140, 856),
            ("Stratum 2 West Catacombs Lower", 620, 656),
            ("Stratum 2 West Catacombs Upper Tomb", 460, 744),
            ("Stratum 2 East Bone Maze Lower", 1620, 656),
            ("Stratum 2 East Bone Maze Upper", 1680, 744),
            ("Stratum 2 Far-East Crypt", 2060, 656),
            ("Stratum 3 West Drowned Hall", 660, 456),
            ("Stratum 3 Grand Flooded Cistern", 1240, 504),
            ("Stratum 3 East Aqueduct", 1900, 456),
            ("Stratum 4 Deep Ossuary", 640, 256),
            ("Stratum 4 Great Dread Cathedral (Boss)", 1360, 272),
            ("Stratum 5 Deep Mine West Ore Seam", 640, 48),
            ("Stratum 5 Deep Mine Central Haulage", 1300, 64),
            ("Stratum 5 Strongbox", 1250, 176),
            ("Stratum 5 Deep Mine East Cavern Breach", 1900, 48),
        ];
        for (name, lx, ly) in checkpoints {
            let (cx, cy) = ((lx / 8) as usize, (ly / 8) as usize);
            let ok = (cx.saturating_sub(3)..=(cx + 3).min(bw - 1))
                .any(|x| (cy.saturating_sub(2)..=(cy + 3).min(bh - 1)).any(|y| seen[y * bw + x]));
            assert!(ok, "Haunted Manor `{name}` at ({lx},{ly}) is NOT reachable without mining!");
        }
    }

    /// Coarse 8×8-block player reachability BFS for the Ruined Citadel: verifies
    /// that a 16×40 player starting outside the West Causeway can enter the
    /// Citadel and reach EVERY wing, upper battlement, Great Hall gallery,
    /// Bell Spire crown, AND all 3 subterranean strata down to the Fallen
    /// Templar's Vaulted Tomb & Royal Reliquary WITHOUT mining!
    #[test]
    fn ruined_citadel_is_enterable_and_fully_reachable_without_mining() {
        // Run the traversal against both plans, after weathering.
        for variant in [0, 1] {
            let seed = (1..64).find(|&seed| hash(&[seed, 0xC0DE]) & 1 == variant).unwrap();
            let site = build_ruined_citadel(seed, 4096, &|_| 4608);
            check_ruined_citadel(&site);
        }
    }

    fn check_ruined_citadel(site: &Site) {
        assert_every_door_is_passable_on_both_sides(site, "Ruined Citadel");
        let bw = (site.w / 8) as usize;
        let bh = (site.h / 8) as usize;

        let blocking = |bx: usize, by: usize| -> bool {
            for dy in 0..8 {
                for dx in 0..8 {
                    let fg = site.fg[(by * 8 + dy) * site.w as usize + (bx * 8 + dx)];
                    if fg.is_solid() && fg != SiteMat::Door {
                        return true;
                    }
                }
            }
            false
        };
        let standable = |bx: usize, by: usize| -> bool {
            if by == 0 {
                return true;
            }
            for dy in 0..8 {
                for dx in 0..8 {
                    let fg = site.fg[((by - 1) * 8 + dy) * site.w as usize + (bx * 8 + dx)];
                    if (fg.is_solid() && fg != SiteMat::Door) || fg == SiteMat::Platform {
                        return true;
                    }
                }
            }
            false
        };
        let fits = |bx: usize, by: usize| -> bool {
            if bx + 1 >= bw || by + 4 >= bh {
                return false;
            }
            (0..5).all(|dy| !blocking(bx, by + dy) && !blocking(bx + 1, by + dy))
        };

        let start = (8usize, (1024 / 8) as usize); // Tier 1 West Siege Causeway approach
        assert!(fits(start.0, start.1), "start spot outside citadel causeway must be clear");
        let mut seen = vec![false; bw * bh];
        let mut q = VecDeque::new();
        seen[start.1 * bw + start.0] = true;
        q.push_back(start);

        while let Some((bx, by)) = q.pop_front() {
            let mut try_push = |nx: usize, ny: usize| {
                if nx < bw && ny < bh && !seen[ny * bw + nx] && fits(nx, ny) {
                    seen[ny * bw + nx] = true;
                    q.push_back((nx, ny));
                }
            };
            for dx in [-1i32, 1] {
                let nx = bx as i32 + dx;
                if nx >= 0 && (nx as usize) < bw {
                    try_push(nx as usize, by);
                    if by + 1 < bh {
                        try_push(nx as usize, by + 1);
                    }
                }
            }
            if by > 0 {
                try_push(bx, by - 1);
            }
            if standable(bx, by) {
                for jump in 1..=7 {
                    if by + jump < bh && fits(bx, by + jump) {
                        try_push(bx, by + jump);
                    } else {
                        break;
                    }
                }
            }
        }

        let checkpoints = [
            // Tier 1 & Tower #1: West Watchtower
            ("Tier 1 West Causeway", 200, 1024),
            ("Tower #1 Portcullis Guardroom", 520, 1024),
            ("Tower #1 Arrow Gallery", 480, 1168),
            ("Tower #1 Watch Captain Chamber", 540, 1312),
            ("Tower #1 Siege Ballista Roof", 520, 1448),
            // Tier 2: Lower Bailey & Twin Sky-Bridges
            ("Tier 2 Lower Bailey Courtyard", 820, 1088),
            ("Sky-Bridge #1 Mid Viaduct", 832, 1312),
            ("Sky-Bridge #2 High Rampart Walk", 840, 1480),
            // Tier 2 & Tower #2: Ruined Castle Chapel & Bell-Lantern Spire
            ("Ruined Castle Chapel Nave", 1160, 1088),
            ("Chapel Upper Organ Loft", 1120, 1312),
            ("Chapel Rooftop Walk", 1080, 1480),
            ("Tower #2 Chapel Spire Belfry", 1200, 1616),
            // Tier 3: Soaring Vaulted Great Hall & Rooftop Rafters
            ("Great Hall West Nave", 1500, 1152),
            ("Great Hall Royal Throne Dais", 1704, 1164),
            ("Great Hall East Nave", 1900, 1152),
            ("Great Hall West Choir Gallery", 1460, 1360),
            ("Great Hall East Choir Gallery", 1920, 1360),
            ("Great Hall High Rafters West", 1520, 1516),
            ("Great Hall High Rafters East", 1888, 1516),
            // Tier 4: 4-Story Labyrinthine Inner Keep Maze
            ("Inner Keep Royal Armory", 2140, 1216),
            ("Inner Keep Guard Checkpoint", 2316, 1216),
            ("Inner Keep Kitchen & Pantry", 2460, 1216),
            ("Inner Keep Raised Pantry Loft", 2520, 1284),
            ("Inner Keep Barracks", 2680, 1216),
            ("Inner Keep Portrait Gallery", 2136, 1360),
            ("Inner Keep War Council", 2300, 1360),
            ("Inner Keep Cloistered Hallway", 2448, 1360),
            ("Inner Keep Alchemist Apothecary", 2560, 1360),
            ("Inner Keep Lower Grand Library", 2692, 1360),
            ("Inner Keep Lord's Bedchamber", 2168, 1504),
            ("Inner Keep Attic Crawlway West", 2320, 1504),
            ("Inner Keep Attic Upper Beams", 2460, 1568),
            ("Inner Keep Upper Library Mezzanine", 2680, 1504),
            ("Inner Keep Battlement Roof", 2420, 1648),
            // Tower #3: Colossal Clock & Sovereign Bell Spire
            ("Clock Spire Level 1 Vault", 2928, 1216),
            ("Clock Spire Level 2 Pendulum Hall", 2928, 1368),
            ("Clock Spire Level 3 Lower Gearworks", 2928, 1520),
            ("Clock Spire Level 4 Rose Clockface", 2928, 1672),
            ("Clock Spire Level 5 Watch-Parapet", 2928, 1880),
            ("Clock Spire West Exterior Balcony", 2760, 1880),
            ("Clock Spire East Exterior Balcony", 3096, 1880),
            ("Clock Spire Level 6 Sovereign Belfry", 2928, 2040),
            // Tower #4: Flying Bridge, Astronomer's Tower & East Cloister
            ("Sky-Bridge #4 High Flying Bridge", 3152, 1520),
            ("Astronomer's Tower Ground Hall", 3344, 1152),
            ("Astronomer's Tower Study", 3344, 1336),
            ("Astronomer's Tower Rose Sanctum", 3344, 1520),
            ("Astronomer's Tower Star Observatory", 3344, 1672),
            ("East Mossy Ruined Cloister", 3620, 1088),
            // Subterranean Stratum 1, 552-Cell Oubliette, Cistern, 3-Tier Catacomb Maze & Cathedral Tomb
            ("Oubliette Pit Top Cell", 456, 856),
            ("Oubliette Pit Tier 2 Cell", 456, 720),
            ("Oubliette Pit Tier 3 Cell", 456, 584),
            ("Oubliette Pit Abyssal Floor", 600, 448),
            ("Dungeon Guardhouse", 1040, 856),
            ("Guardhouse Warden Mezzanine", 1200, 932),
            ("Smugglers' Provision Vaults", 1720, 888),
            ("Inner Keep Undercroft Vault", 2680, 856),
            ("Grand Flooded Cistern Catwalk", 1204, 448),
            ("Catacomb Maze Top West", 1820, 688),
            ("Catacomb Maze Top East", 2840, 688),
            ("Catacomb Maze Mid West", 1720, 568),
            ("Catacomb Maze Mid Center", 2400, 568),
            ("Catacomb Maze Mid East", 2980, 568),
            ("Catacomb Maze Bottom Spider Nest", 2260, 448),
            ("Catacomb Maze Bottom Reliquary Entry", 2820, 448),
            ("West Ceremonial Hall of Kings", 960, 144),
            ("Cathedral Tomb Arena (Fallen Templar)", 1840, 72),
            ("Cathedral Tomb West Balcony", 1448, 168),
            ("Cathedral Tomb East Balcony", 2232, 168),
            ("East Lower Royal Reliquary Vault", 2520, 64),
            ("East Upper Royal Reliquary Gallery", 2680, 192),
        ];
        for (name, lx, ly) in checkpoints {
            let (cx, cy) = ((lx / 8) as usize, (ly / 8) as usize);
            let ok = (cx.saturating_sub(3)..=(cx + 3).min(bw - 1))
                .any(|x| (cy.saturating_sub(2)..=(cy + 3).min(bh - 1)).any(|y| seen[y * bw + x]));
            assert!(ok, "Ruined Citadel `{name}` at ({lx},{ly}) is NOT reachable without mining!");
        }
    }

    #[test]
    fn medium_worlds_place_both_haunted_manor_and_colossal_ruined_citadel() {
        for seed in 1..=3 {
            let plan = crate::plan::WorldPlan::new(seed, crate::plan::Preset::Medium);
            let manor = plan.sites.list.iter().find(|s| s.kind == SiteKind::HauntedMansion);
            let citadel = plan.sites.list.iter().find(|s| s.kind == SiteKind::RuinedCitadel);
            assert!(manor.is_some(), "seed {seed} medium world missing HauntedMansion");
            assert!(citadel.is_some(), "seed {seed} medium world missing RuinedCitadel");
            let (m, c) = (manor.unwrap(), citadel.unwrap());
            assert!(c.x0 >= m.x0 + m.w || m.x0 >= c.x0 + c.w, "seed {seed}: manor {:?} overlaps citadel {:?}", m.bbox(), c.bbox());
            let sky_floor = plan.band_span(Band::Sky).0;
            let headroom = sky_floor - (c.y0 + c.h);
            eprintln!("seed {seed} medium: citadel={:?} sky_floor={sky_floor} headroom={headroom} manor={:?}", c.bbox(), m.bbox());
            assert!(headroom > 1000, "colossal citadel should sit far below sky islands on medium worlds, got headroom={headroom}");
        }
    }
}
