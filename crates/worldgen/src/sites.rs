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
        // Tapered fluted shaft.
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
                put(self, cx + dx, ly, SiteMat::FlutedColumn);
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
                            if near_door {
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
    c.spawn(580, s2_y, Spawn::Creature("skeleton_mage"));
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
    c.spawn(1980, s3_y, Spawn::Creature("skeleton_mage"));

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
    c.spawn(1360, s4_y + 16, Spawn::Chest);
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
    // Rotting timber support frames along the mine tunnels (bg posts + overhead beams).
    for tx in (430..960).step_by(72) {
        c.rect_bg(tx, s5_y, tx + 6, m_hi - 10, SiteMat::Timber);
        c.rect_bg(tx - 6, m_hi - 16, tx + 44, m_hi - 10, SiteMat::Timber);
    }
    for tx in (430..780).step_by(76) {
        c.rect_bg(tx, m_hi, tx + 6, s4_y - 24, SiteMat::Timber);
        c.rect_bg(tx - 6, s4_y - 30, tx + 44, s4_y - 24, SiteMat::Timber);
    }
    c.cave_intrusion(seed ^ 0xD1, 460, m_hi - 10, 38, 16, SiteMat::Stone);
    c.cave_intrusion(seed ^ 0xD2, 870, m_hi - 10, 42, 18, SiteMat::Basalt);
    c.spawn(436, s5_y, Spawn::Chest);
    c.spawn(456, s5_y, Spawn::Station("crate"));
    c.spawn(480, s5_y, Spawn::Station("barrel"));
    c.spawn(640, s5_y, Spawn::Creature("spider"));
    c.spawn(840, s5_y, Spawn::Creature("zombie_crimson"));
    c.spawn(610, m_hi, Spawn::Creature("skeleton_mage"));

    // 5B. Central Grand Collapsed Mine Haulage Hall (992..1688) — multi-level timber scaffold!
    c.vaulted_chamber(992, s5_y - 8, 1696, s4_y - 16, 10, 26, SiteMat::Stone, SiteMat::Basalt);
    c.wooden_door(992, s5_y, SiteMat::WoodWall);
    for tx in (1060..1640).step_by(88) {
        c.rect_bg(tx, s5_y, tx + 8, s4_y - 28, SiteMat::Timber);
        c.rect_bg(tx - 10, s5_y + 64, tx + 64, s5_y + 70, SiteMat::Timber);
        c.rect_bg(tx - 10, s5_y + 132, tx + 64, s5_y + 138, SiteMat::Timber);
    }
    c.platform(1040, 1260, s5_y + 66);
    c.platform(1340, 1580, s5_y + 66);
    c.platform(1160, 1460, s5_y + 124);
    c.cave_intrusion(seed ^ 0xD3, 1240, s4_y - 24, 54, 22, SiteMat::Stone);
    c.cave_intrusion(seed ^ 0xD4, 1510, s4_y - 20, 48, 20, SiteMat::Basalt);
    c.spawn(1100, s5_y, Spawn::Station("barrel"));
    c.spawn(1124, s5_y, Spawn::Station("crate"));
    c.spawn(1300, s5_y + 128, Spawn::Chest);
    c.spawn(1220, s5_y, Spawn::Creature("armored_skeleton"));
    c.spawn(1420, s5_y + 70, Spawn::Creature("chain_wraith"));
    c.spawn(1540, s5_y, Spawn::Creature("spider"));
    c.marker(1320, s5_y + 8, SiteMarkerKind::Lore("manor_deep_mine"));

    // 5C. East Deep Shaft & Breached Cavern Drop (1688..2160) — links up to Cathedral & down to Caverns!
    c.vaulted_chamber(1688, s5_y - 8, 2160, s4_y - 16, 10, 22, SiteMat::Stone, SiteMat::Basalt);
    c.wooden_door(1688, s5_y, SiteMat::WoodWall);
    // Second vertical mine shaft connecting East Cathedral / Aqueduct down into East Mine!
    c.stair_shaft(1744, 1808, s5_y, s4_y, SiteMat::WoodWall);
    for tx in (1840..2110).step_by(84) {
        c.rect_bg(tx, s5_y, tx + 7, s4_y - 28, SiteMat::Timber);
        c.rect_bg(tx - 8, s4_y - 34, tx + 52, s4_y - 28, SiteMat::Timber);
    }
    // Natural broken floor chute at bottom of the East Mine opening downward into the world's caverns!
    c.rect(1984, 0, 2048, s5_y + 4, SiteMat::Air, SiteMat::Keep);
    c.platform(1980, 2052, s5_y - 2);
    c.spawn(1900, s5_y, Spawn::Creature("necromancer"));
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
    c.spawn(sp0 + 44, y_g + 26, Spawn::Station("banner_red"));
    c.spawn(sp0 + 88, y_g + 26, Spawn::Station("painting"));
    c.spawn(sp0 + 116, y_g, Spawn::Station("candelabra"));
    c.spawn((sp0 + sp1) / 2, y_g + 250, Spawn::Creature("chain_wraith"));
    c.spawn((sp0 + sp1) / 2, spire_top - 30, Spawn::Chest);
    c.marker(sp0 + 72, y_g + 4, SiteMarkerKind::Lore("manor_vestibule"));

    // 5B. COMPRESSION — Claustrophobic West Portrait Hallway (696..1080, low 76-tall!)
    //     + Two partitioned dark parlors/studies directly overhead with branching stairwells!
    let corr_top = y_g + 80;
    c.vaulted_chamber(co0 - 4, y_g - 8, co1 + 4, corr_top, 8, 10, SiteMat::CryptStone, SiteMat::WoodWall);
    c.wooden_door(co0, y_g, SiteMat::WoodWall);
    // Mid-hallway heavy interior door creating a tense 2-segment corridor!
    c.rect(880, y_g, 888, corr_top - 4, SiteMat::CryptStone, SiteMat::WoodWall);
    c.wooden_door(880, y_g, SiteMat::WoodWall);
    c.spawn(756, y_g + 24, Spawn::Station("painting"));
    c.spawn(824, y_g + 22, Spawn::Station("banner_red"));
    c.spawn(948, y_g + 24, Spawn::Station("painting"));
    c.spawn(1024, y_g + 26, Spawn::Station("wall_shelf"));
    c.spawn(796, y_g, Spawn::Station("chair"));
    c.spawn(988, y_g, Spawn::Station("table"));
    c.spawn(924, y_g, Spawn::Creature("skeleton"));
    c.spawn(1020, y_g, Spawn::Creature("rat_lithe"));

    // Two Partitioned Dark Parlors directly above West Corridor (corr_top..f2_y)
    c.vaulted_chamber(co0 - 4, corr_top - 4, co1 + 4, f2_y, 8, 12, SiteMat::CryptStone, SiteMat::Plaster);
    c.rect(880, corr_top, 888, f2_y - 4, SiteMat::CryptStone, SiteMat::Plaster);
    c.wooden_door(880, corr_top, SiteMat::Plaster);
    c.stair_shaft(984, 1048, y_g, corr_top + 4, SiteMat::WoodWall);
    c.spawn(756, corr_top + 4, Spawn::Station("bookcase"));
    c.spawn(808, corr_top + 4, Spawn::Station("table"));
    c.spawn(844, corr_top + 4, Spawn::Station("chair"));
    c.spawn(932, corr_top + 26, Spawn::Station("painting"));
    c.spawn(732, corr_top + 4, Spawn::Chest);
    c.spawn(920, corr_top + 4, Spawn::Creature("zombie"));

    // 5C. RELEASE 1 — Grand Double-Height Dark Foyer (1080..1296, soaring 168-tall hall!)
    c.vaulted_chamber(fo0 - 4, y_g - 8, fo1 + 4, f2_y + 4, 8, 28, SiteMat::CryptStone, SiteMat::StoneWall);
    c.wooden_door(fo0, y_g, SiteMat::StoneWall);
    c.rose_window((fo0 + fo1) / 2, y_g + 114, 18, SiteMat::CarvedStone, SiteMat::LeadedGlass);
    c.spawn(fo0 + 52, y_g + 28, Spawn::Station("banner_red"));
    c.spawn(fo1 - 52, y_g + 28, Spawn::Station("banner_red"));
    c.spawn((fo0 + fo1) / 2, f2_y - 31, Spawn::Station("chandelier"));
    for step in 0..4 {
        let sx0 = fo0 + 24 + step * 32;
        let sy = y_g + 38 + step * 36;
        c.platform(sx0, (sx0 + 60).min(fo1 - 16), sy);
    }
    c.platform(fo0 + 18, fo1 - 18, f2_y - 4);
    c.spawn(fo0 + 92, y_g, Spawn::Creature("armored_skeleton"));

    // 5D. COMPRESSION — Butler's Dark Passage & Trophy Alcove (1296..1448, low 80-tall link!)
    c.vaulted_chamber(bu0 - 4, y_g - 8, bu1 + 4, corr_top, 8, 10, SiteMat::CryptStone, SiteMat::WoodWall);
    c.wooden_door(bu0, y_g, SiteMat::WoodWall);
    c.spawn(bu0 + 56, y_g + 24, Spawn::Station("painting"));
    c.spawn(bu0 + 96, y_g, Spawn::Station("barrel"));
    c.spawn(bu0 + 118, y_g, Spawn::Station("crate"));
    c.spawn(bu0 + 76, y_g, Spawn::Creature("skeleton"));
    // Hidden mezzanine gallery above Butler's Passage connecting Foyer landing to Library!
    c.vaulted_chamber(bu0 - 4, corr_top - 4, bu1 + 4, f2_y, 8, 12, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft(bu0 + 48, bu0 + 104, y_g, corr_top + 4, SiteMat::WoodWall);
    c.spawn(bu0 + 36, corr_top + 4, Spawn::Chest);
    c.spawn(bu0 + 112, corr_top + 4, Spawn::Creature("zombie_crimson"));

    // 5E. RELEASE 2 — Colossal Abandoned Dining / Banquet Hall (1448..1784 — 336 × 168!)
    c.vaulted_chamber(ba0 - 4, y_g - 8, ba1 + 4, f2_y + 4, 8, 30, SiteMat::CryptStone, SiteMat::Plaster);
    c.wooden_door(ba0, y_g, SiteMat::Plaster);
    for px in [1518, 1616, 1714] {
        c.classical_column(px, y_g, 156, 6, None, true, seed ^ px as u64);
    }
    c.lancet_window(1566, y_g + 38, 7, 74, SiteMat::CarvedStone, SiteMat::LeadedGlass);
    c.lancet_window(1666, y_g + 38, 7, 74, SiteMat::CarvedStone, SiteMat::LeadedGlass);
    for tx in [1508, 1582, 1656, 1720] {
        c.spawn(tx, y_g, Spawn::Station("table"));
    }
    for cx_ch in [1484, 1554, 1628, 1696] {
        c.spawn(cx_ch, y_g, Spawn::Station("chair"));
    }
    c.spawn(1544, y_g + 30, Spawn::Station("painting"));
    c.spawn(1684, y_g + 30, Spawn::Station("painting"));
    c.spawn(1616, y_g + 26, Spawn::Station("banner_red"));
    c.platform(ba0 + 28, ba0 + 128, y_g + 68);
    c.platform(ba1 - 128, ba1 - 28, y_g + 68);
    c.platform(1560, 1672, y_g + 112);
    c.spawn(1530, y_g, Spawn::Creature("armored_skeleton"));
    c.spawn(1680, y_g, Spawn::Creature("skeleton_archer"));
    c.spawn(1616, y_g + 116, Spawn::Creature("chain_wraith"));

    // 5F. COMPRESSION — Servants' Pantry & ENCLOSED BASEMENT STAIRWELL (1784..2016)!
    c.vaulted_chamber(sv0 - 4, y_g - 8, sv1 + 4, y_g + 104, 8, 12, SiteMat::CryptStone, SiteMat::WoodWall);
    c.wooden_door(sv0, y_g, SiteMat::WoodWall);
    c.spawn(1824, y_g, Spawn::Station("barrel"));
    c.spawn(1846, y_g, Spawn::Station("crate"));
    c.spawn(1870, y_g, Spawn::Station("table"));
    c.spawn(1848, y_g + 30, Spawn::Station("wall_shelf"));
    // WIDE, CLEAR, GUARANTEED-WALKABLE STAIR-SHAFT DESCENDING TO STRATUM 1 WINE CELLARS!
    c.stair_shaft(1904, 1984, s1_y, y_g, SiteMat::StoneWall);
    c.spawn(1884, y_g, Spawn::Creature("zombie"));

    // 5G. RELEASE 3 — Half-Collapsed East Conservatory / Garden Exit (2016..2256)
    c.vaulted_chamber(cn0 - 4, y_g - 8, cn1, y_g + 144, 8, 28, SiteMat::CarvedStone, SiteMat::StoneWall);
    c.wooden_door(cn0, y_g, SiteMat::StoneWall);
    c.wooden_door(cn1 - 8, y_g, SiteMat::Keep);
    c.lancet_window(2090, y_g + 22, 11, 74, SiteMat::CarvedStone, SiteMat::StainedGlass);
    c.lancet_window(2172, y_g + 22, 11, 74, SiteMat::CarvedStone, SiteMat::LeadedGlass);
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
    c.spawn(2110, y_g, Spawn::Creature("zombie_warlock"));

    // =========================================================================
    // SURFACE MANOR — FLOOR 2: BRANCHING BEDCHAMBERS, TWO-STORY LIBRARY & ATTICS
    // =========================================================================
    // 6A. Bedchamber Wing & Portrait Corridor (696..1448, f2_y..f3_y)
    c.vaulted_chamber(co0 - 4, f2_y - 4, bu1 + 4, f3_y, 8, 16, SiteMat::CryptStone, SiteMat::Plaster);
    c.wooden_door(co0, f2_y, SiteMat::Plaster);
    c.rect_fg(fo0 + 56, f2_y - 10, fo1 - 32, f2_y + 4, SiteMat::Air);
    c.platform(fo0 + 52, fo1 - 28, f2_y - 4);
    // Partition into 3 separate closed chambers + central portrait gallery hallway!
    c.rect(864, f2_y, 872, f3_y - 8, SiteMat::CryptStone, SiteMat::Plaster);
    c.rect(1032, f2_y, 1040, f3_y - 8, SiteMat::CryptStone, SiteMat::Plaster);
    c.rect(1288, f2_y, 1296, f3_y - 8, SiteMat::CryptStone, SiteMat::Plaster);
    c.wooden_door(864, f2_y, SiteMat::Plaster);
    c.wooden_door(1032, f2_y, SiteMat::Plaster);
    c.wooden_door(1288, f2_y, SiteMat::Plaster);
    // Bedroom 1 (704..864)
    c.spawn(752, f2_y, Spawn::Station("bed"));
    c.spawn(808, f2_y, Spawn::Station("table"));
    c.spawn(834, f2_y, Spawn::Station("chair"));
    c.spawn(780, f2_y + 28, Spawn::Station("painting"));
    c.spawn(790, f2_y, Spawn::Creature("zombie_crimson"));
    // Bedroom 2 (872..1032)
    c.spawn(924, f2_y, Spawn::Station("bed"));
    c.spawn(980, f2_y, Spawn::Station("bookcase"));
    c.spawn(940, f2_y + 28, Spawn::Station("painting"));
    c.spawn(956, f2_y, Spawn::Chest);
    // Portrait Landing (1040..1288)
    c.spawn(1110, f2_y + 28, Spawn::Station("painting"));
    c.spawn(1210, f2_y + 28, Spawn::Station("painting"));
    c.spawn(1160, f2_y, Spawn::Creature("skeleton_mage"));
    // East Gallery Vestibule (1296..1448) — tight darkened anteroom before the Library!
    c.spawn(1348, f2_y + 26, Spawn::Station("banner_red"));
    c.spawn(1396, f2_y + 28, Spawn::Station("painting"));
    c.spawn(1372, f2_y, Spawn::Creature("armored_skeleton"));

    // 6B. Two-Story Abandoned Library (1448..1784, f2_y..f2_y+152!)
    let lib_top = f2_y + 152;
    c.vaulted_chamber(ba0 - 4, f2_y - 4, ba1 + 4, lib_top, 8, 22, SiteMat::CryptStone, SiteMat::WoodWall);
    c.wooden_door(ba0, f2_y, SiteMat::WoodWall);
    for bx in [1484, 1542, 1600, 1682, 1738] {
        c.spawn(bx, f2_y, Spawn::Station("bookcase"));
    }
    for bx in [1496, 1576, 1656] {
        c.bg_bookshelf(bx, f2_y + 72, bx + 48, lib_top - 16);
    }
    c.spawn(1640, f2_y, Spawn::Station("table"));
    c.spawn(1616, f2_y, Spawn::Station("chair"));
    c.platform(ba0 + 24, ba1 - 24, f2_y + 66);
    c.spawn(1540, f2_y + 70, Spawn::Chest);
    c.spawn(1632, f2_y, Spawn::Creature("necromancer"));
    c.spawn(1700, f2_y + 70, Spawn::Creature("skeleton_mage"));
    c.marker(1640, f2_y + 8, SiteMarkerKind::Lore("manor_library"));

    // Secret Study hidden behind `FalseAshlar` wall east of the Library!
    c.vaulted_chamber(sv0 - 4, y_g + 100, sv1 + 4, f3_y, 8, 16, SiteMat::CryptStone, SiteMat::WoodWall);
    c.rect_fg(ba1 - 6, f2_y, ba1 + 8, f2_y + 56, SiteMat::FalseAshlar);
    c.lancet_window((sv0 + sv1) / 2, y_g + 142, 7, 56, SiteMat::CarvedStone, SiteMat::LeadedGlass);
    c.spawn(sv0 + 52, y_g + 108, Spawn::Station("bookcase"));
    c.spawn(sv0 + 96, y_g + 108, Spawn::Station("table"));
    c.spawn(sv0 + 136, y_g + 108, Spawn::Chest);
    c.spawn(sv0 + 172, y_g + 108, Spawn::Prop("candle"));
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
    c.stair_shaft_with_headroom(1056, 1112, f2_y, f3_y, 26, SiteMat::WoodWall);
    c.spawn(920, f3_y, Spawn::Station("crate"));
    c.spawn(944, f3_y, Spawn::Station("barrel"));
    for bx in [980, 1040, 1120, 1200] {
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
    c.stair_shaft_with_headroom(1584, 1640, f2_y + 66, lib_top, 26, SiteMat::WoodWall);
    c.spawn(1530, lib_top, Spawn::Station("crate"));
    for bx in [1560, 1630, 1690] {
        c.spawn(bx, lib_top + 38, Spawn::Creature("vampire_bat"));
    }
    c.spawn(1710, lib_top, Spawn::Chest);

    // Servants' wing dark-slate pitched roof.
    c.pitched_roof(sv0 - 4, sv1 + 6, f3_y - 6, 68, 10, SiteMat::Slate, SiteMat::WoodWall, SiteMat::Timber);

    // Organic weathering (roof collapse kept high on attics so floors/doors stay intact!).
    c.weather(seed, Weather { collapse: 0.16, collapse_y0: f3_y + 30, wear: 0.36, erode: 0.32, moss: 0.34, vines: 0.05, glow_vines: false, webs: 0.34, charred: false });
    c.finish(SiteKind::HauntedMansion, (cx, ground), 0.16, 0.30)
}

// ---------------------------------------------------------------------------
// 3b. The Ruined Citadel (2,720×1,520 Stormveil-Style 3-Tier Vertical Fortress)
//     A mind-bending Elden Ring / Castlevania hillside castle climbing 792 cells
//     into the sky with 640 cells of vertical dungeon chasm below:
//     - Stepped 3-Tier Surface Ascent: Lower Gatehouse (704) → Mid Bailey &
//       Ruined Castle Chapel (768) → Upper Great Hall & Keep (832)
//     - Playable High Sky-Bridge (1008) leaping over the Mid Bailey & Chapel
//       to the Great Hall's shattered rooftop & rafters (infiltrate from ABOVE
//       and cut swaying flaming Iron Wheel Chandeliers onto the knights below!)
//     - Towering Clock & Bell Spire (rising to 1496) with broken bronze gears
//       and a heavy climbable anchor chain
//     - Vertical 352-cell Hanging Oubliette Pit ringed with barred cells,
//       swaying Hanging Iron Cages, clanking dungeon chains, and a climbable
//       central anchor chain plunging down to the Soaring Drowned Cistern &
//       Lord Commander's Cathedral Tomb (Fallen Templar)!
// ---------------------------------------------------------------------------

fn build_ruined_citadel(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 2720;
    let h = 1520;
    let ground = surface(cx);
    // Tier 1 West Causeway & Barbican sits at `y_low = 704`; the fortress climbs
    // dramatically east across 3 stepped hillside elevations!
    let y_low = 704;
    let y_mid = 768; // +64 higher: Mid Bailey Courtyard, Ruined Chapel & East Cloister
    let y_high = 832; // +128 higher: Upper Great Hall, Armory & Barracks
    let y_barb2 = 856; // Barbican upper watchroom
    let y_barb_top = 968; // Barbican siege battlement roof
    let y_sky = 1008; // High Sky-Bridge, Chapel Roof, Great Hall Choir Galleries & War Council
    let y_rafter = 1136; // Playable Great Hall rafters right under the roof skylight breaches!
    let y_f3 = 1160; // Clockwork Mechanism Chamber inside the Spire
    let y_f4 = 1296; // Shattered Belfry Crown (spire peak rises to 1496!)

    // Under-Citadel vertical strata (all multiples of 8!).
    let oub_bot = 328; // Bottom of the 352-cell-deep Vertical Hanging Oubliette Pit & Drowned Cistern
    let oub_mid = 432; // Mid-tier Oubliette hanging prison cells
    let s1_y = 544; // Upper Oubliette Gallery & Dungeon Guardroom
    let s1_e = 576; // Raised East Provision Cellar & Alchemical Store
    let s2_hi = 424; // Split-level East Catacomb Upper Ossuary
    let s3_w = 96; // West Ceremonial Ossuary stepping down to Tomb
    let s3_y = 64; // Lord Commander's Cathedral Tomb (Fallen Templar) & Royal Reliquary

    let x0 = ((cx - w / 2) / 8) * 8;
    let y0 = ((ground - y_low) / 8) * 8;
    let mut c = Canvas::new(x0, y0, w, h);

    // Horizontal zones (all block-aligned).
    let (ba0, ba1) = (368, 576); // Tier 1: West Barbican & Portcullis Gatehouse
    let (cy0, cy1) = (576, 960); // Tier 2: Sweeping Ramp + Mid Bailey Courtyard + Sky-Bridge overhead
    let (ch0, ch1) = (960, 1200); // Tier 2: Ruined Gothic Castle Chapel (with Pipe Organ & Rose Window)
    let (gh0, gh1) = (1200, 1760); // Tier 3: Soaring Vaulted Great Hall + Playable Rooftop & Rafters
    let (ek0, ek1) = (1760, 2200); // Tier 3: East Keep Wing (Armory, Barracks, War Council / Scriptorium)
    let (sp0, sp1) = (1968, 2192); // Towering Clock & Bell Spire rising to 1496!
    let (cl0, cl1) = (2200, 2552); // East Stepped Descent & Ruined Cloister

    // Stepped 3-tier terrain-hugging stone foundation plinths!
    c.foundation(40, ba1 + 16, y_low, SiteMat::Ashlar, surface);
    c.foundation(ba1, ch1 + 16, y_mid, SiteMat::Ashlar, surface);
    c.foundation(ch1, ek1 + 16, y_high, SiteMat::Ashlar, surface);
    c.foundation(ek1, cl1 + 8, y_mid, SiteMat::Ashlar, surface);

    // Clear open sky over the West Causeway, Barbican Roof, Mid Bailey, Chapel Rooftop,
    // Great Hall exterior sky, East Cloister, and East Exit so hills never clip!
    c.rect(0, y_low, ba0, h, SiteMat::Air, SiteMat::Air);
    c.rect(ba0 - 24, y_barb_top, ba1 + 16, h, SiteMat::Air, SiteMat::Air);
    c.rect(cy0, y_low, 672, h, SiteMat::Air, SiteMat::Air);
    c.rect(672, y_mid, cy1, h, SiteMat::Air, SiteMat::Air);
    c.rect(ch0, y_sky, ch1, h, SiteMat::Air, SiteMat::Air);
    c.rect(cl0, y_mid, w, h, SiteMat::Air, SiteMat::Air);

    // =========================================================================
    // 1. TIER 1 (`y_low = 704`): WEST SIEGE CAUSEWAY & BARBICAN GATEHOUSE (0..576)
    // =========================================================================
    c.rect(40, y_low - 8, ba0 + 8, y_low, SiteMat::Cobblestone, SiteMat::Ashlar);
    // Smooth sloped cobblestone approaches at both West (y_low) and East (y_mid) flanks!
    for (side, edge, floor_y) in [(-1i32, 40i32, y_low), (1, 2552, y_mid)] {
        let g_here = (surface(x0 + edge) - y0).clamp(floor_y - 120, floor_y + 120);
        if g_here < floor_y - 4 {
            let ramp_len = ((floor_y - g_here) * 2).min(216);
            for step in 0..ramp_len {
                let lx = edge + side * step;
                let ry = floor_y - (step / 2);
                for ly in (ry - 10).max(8)..ry {
                    c.set_fg(lx, ly, SiteMat::Cobblestone);
                }
                for ly in ry..(ry + 160).min(h) {
                    c.set(lx, ly, SiteMat::Air, SiteMat::Air);
                }
            }
        } else if g_here > floor_y + 4 {
            let ramp_len = ((g_here - floor_y) * 2).min(216);
            for step in 0..ramp_len {
                let lx = edge + side * step;
                let ry = floor_y + (step / 2);
                for ly in ry..(ry + 160).min(h) {
                    c.set(lx, ly, SiteMat::Air, SiteMat::Air);
                }
            }
        }
    }
    c.citadel_arcade_arch(136, y_low, 42, 64, 92, 16, y_low + 114, SiteMat::Ashlar, SiteMat::SculptedStone);
    c.classical_column(236, y_low, 92, 7, Some(54), true, seed ^ 0xA1);
    c.eerie_statue(296, y_low, 2, seed ^ 0xA2);
    c.gravestone(188, y_low, 22, -2);
    c.spawn(168, y_low, Spawn::Station("barrel"));
    c.spawn(192, y_low, Spawn::Station("crate"));
    c.spawn(260, y_low, Spawn::Station("stone_urn"));
    c.spawn(340, y_low, Spawn::Station("brazier"));
    c.spawn(240, y_low, Spawn::Creature("skeleton"));

    // Lower Barbican Gatehouse (`368..576`, `y_low..y_barb_top`).
    c.buttress(ba0 - 2, y_low, 210, -1, 18, SiteMat::Ashlar);
    c.rect(ba0, y_low, ba1, y_barb2, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(ba0 + 16, y_low, ba1 - 8, y_barb2 - 12, SiteMat::Air, SiteMat::StoneWall);
    c.pointed_arch_cut(ba0 + 24, y_low, 24, 56, 78, SiteMat::StoneWall);
    for dx in (-18..=18).step_by(6) {
        for dy in 1..=14 {
            c.set_bg(ba0 + 24 + dx, y_low + 76 - dy, SiteMat::Basalt);
        }
    }
    c.citadel_door(416, y_low, SiteMat::StoneWall);
    c.citadel_door(ba1 - 8, y_low, SiteMat::StoneWall);
    c.bg_niche(516, y_low + 16, 14, 48, SiteMat::SculptedStone, SiteMat::CryptStone);
    c.spawn(480, y_low, Spawn::Station("armor_stand"));
    c.spawn(532, y_low, Spawn::Station("weapon_rack"));
    c.spawn(552, y_low, Spawn::Station("barrel"));
    c.spawn(516, y_low + 32, Spawn::Station("banner_red"));
    c.spawn(504, y_barb2 - 14, Spawn::Hanging(HangingKind::Lantern, 40));
    c.spawn(500, y_low, Spawn::Creature("armored_skeleton"));

    // Barbican Upper Watchroom (`y_barb2 = 856`) & Siege Battlement Roof (`y_barb_top = 968`).
    c.rect(ba0, y_barb2 - 12, ba1, y_barb_top, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(ba0 + 12, y_barb2, ba1 - 12, y_barb_top - 10, SiteMat::Air, SiteMat::StoneWall);
    c.lancet_window(ba0 + 52, y_barb2 + 22, 6, 48, SiteMat::SculptedStone, SiteMat::LeadedGlass);
    c.lancet_window(ba1 - 52, y_barb2 + 22, 6, 48, SiteMat::SculptedStone, SiteMat::LeadedGlass);
    c.stair_shaft(436, 492, y_low, y_barb2, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(436, 492, y_barb2, y_barb_top, 36, SiteMat::Keep);
    c.spawn(524, y_barb2, Spawn::Station("weapon_rack"));
    c.spawn(532, y_barb2, Spawn::Creature("skeleton_archer"));

    // Open Barbican Battlement Roof (`y_barb_top = 968`) with Ruined Siege Ballista!
    c.corbeled_battlement(ba0 - 2, ba0 + 44, y_barb_top, 10, 8, 16, SiteMat::Ashlar, seed ^ 0xB1);
    c.rect(ba0 + 40, y_barb_top - 10, ba1 + 4, y_barb_top, SiteMat::Ashlar, SiteMat::Ashlar);
    for lx in (ba0 + 44)..(ba1 - 8) {
        let off = (lx - ba0).rem_euclid(18);
        let bh = if off < 10 { 14 } else { 7 };
        for dy in 0..bh {
            c.set_bg(lx, y_barb_top + dy, SiteMat::Ashlar);
        }
    }
    c.rect_fg(436, y_barb_top - 10, 492, y_barb_top + 40, SiteMat::Air);
    c.platform(436, 492, y_barb_top - 4);
    c.spawn(ba0 + 42, y_barb_top, Spawn::Station("ballista"));
    c.spawn(ba1 - 56, y_barb_top, Spawn::Chest);
    c.spawn(ba0 + 112, y_barb_top, Spawn::Creature("skeleton_archer"));

    // =========================================================================
    // 2. TIER 2 (`y_mid = 768`): SWEEPING ASCENT, MID BAILEY & HIGH SKY-BRIDGE (576..960)
    // =========================================================================
    // Flat threshold east of Barbican door (576..596 at y_low), then grand 8-step
    // stone causeway staircase climbing 64 cells UP (704 -> 768) into the Mid Bailey!
    c.rect(576, y_low - 12, 600, y_low, SiteMat::Cobblestone, SiteMat::Ashlar);
    for step in 0..8 {
        let sx0 = 600 + step * 9;
        let sx1 = sx0 + 9;
        let sy = y_low + (step + 1) * 8;
        c.rect(sx0, y_low - 12, sx1, sy, SiteMat::Ashlar, SiteMat::Ashlar);
        c.rect_fg(sx0, sy - 4, sx1, sy, SiteMat::Cobblestone);
    }
    c.rect(672, y_mid - 8, cy1 + 8, y_mid, SiteMat::Cobblestone, SiteMat::Ashlar);

    // SOARING HIGH SKY-BRIDGE (`y_sky = 1008`) leaping 240 cells above the Mid Bailey!
    // Stepped stone flying-buttress parapet climbs 40 cells UP (`968 -> 1008`) from Barbican Roof!
    for step in 0..5 {
        let sx0 = ba1 + step * 8;
        let sy = y_barb_top + (step + 1) * 8;
        c.rect(sx0, sy - 10, sx0 + 10, sy, SiteMat::Ashlar, SiteMat::Ashlar);
    }
    // 3 monumental pointed Gothic stone viaduct arches supporting the Sky-Bridge (`bg`).
    for ax in [640, 768, 896] {
        c.citadel_arcade_arch(ax, y_mid, 54, 128, 198, 20, y_sky - 12, SiteMat::Ashlar, SiteMat::SculptedStone);
    }
    c.corbeled_battlement(616, 756, y_sky, 12, 8, 14, SiteMat::Ashlar, seed ^ 0xC1);
    c.corbeled_battlement(804, cy1, y_sky, 12, 8, 14, SiteMat::Ashlar, seed ^ 0xC2);
    c.rect_fg(616, y_sky, cy1, y_sky + 68, SiteMat::Air);
    for lx in 616..cy1 {
        if (756..804).contains(&lx) {
            continue;
        }
        let off = (lx - 616).rem_euclid(20);
        let top_h = if off < 12 { 16 } else { 8 };
        for dy in 0..top_h {
            if dy >= top_h - 2 && (off == 0 || off == 11) {
                continue;
            }
            c.set_bg(lx, y_sky + dy, SiteMat::Ashlar);
        }
    }
    // Broken timber siege bridge over the Sky-Bridge gap (756..804) + dangling chains underneath!
    c.platform(752, 808, y_sky - 4);
    c.spawn(692, y_sky - 12, Spawn::Hanging(HangingKind::Chain, 62));
    c.spawn(844, y_sky - 12, Spawn::Hanging(HangingKind::Cage, 76));
    c.spawn(684, y_sky, Spawn::Station("ballista"));
    c.spawn(868, y_sky, Spawn::Station("brazier"));
    c.spawn(716, y_sky, Spawn::Creature("skeleton_archer"));
    c.spawn(900, y_sky, Spawn::Creature("skeleton_archer"));

    // Mid Bailey Courtyard ground features (`y_mid = 768`).
    c.dead_tree(704, y_mid, 118, 1, seed ^ 0xC3);
    c.eerie_statue(756, y_mid, 0, seed ^ 0xC4);
    // Ruined Castle Forge lean-to (`796..920`).
    for lx in 796..920 {
        let roof_y = y_mid + 64 - ((lx - 796) / 10);
        for dy in 0..5 {
            c.set_bg(lx, roof_y + dy, SiteMat::Timber);
        }
    }
    for px in [800, 912] {
        for ly in y_mid..(y_mid + 62) {
            c.set_bg(px, ly, SiteMat::Timber);
            c.set_bg(px + 1, ly, SiteMat::Timber);
        }
    }
    c.spawn(816, y_mid, Spawn::Station("furnace"));
    c.spawn(856, y_mid, Spawn::Station("anvil"));
    c.spawn(892, y_mid, Spawn::Station("workbench"));
    c.spawn(736, y_mid, Spawn::Station("stone_urn"));
    c.spawn(932, y_mid, Spawn::Station("crate"));
    c.spawn(790, y_mid, Spawn::Creature("skeleton"));
    c.spawn(912, y_mid, Spawn::Creature("armored_skeleton"));

    // =========================================================================
    // 3. TIER 2 (`y_mid = 768`): THE RUINED CASTLE CHAPEL (960..1200)
    //    Vaulted gothic nave with shattered Pipe Organ, giant stained-glass
    //    Rose Window, breakable oak Pews, Lectern, swaying Lanterns, grand
    //    Chancel Stair climbing +64 UP into Tier 3 Great Hall, AND crenellated
    //    playable rooftop linking Sky-Bridge directly to Great Hall!
    // =========================================================================
    c.rect(ch0, y_mid, ch1, y_sky, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(ch0 + 12, y_mid, ch1 - 10, y_sky - 12, SiteMat::Air, SiteMat::StoneWall);
    // Crenellated playable Chapel Rooftop parapet (`y_sky = 1008`) continuing the Sky-Bridge!
    for lx in ch0..ch1 {
        let off = (lx - ch0).rem_euclid(20);
        let bh = if off < 12 { 14 } else { 7 };
        for dy in 0..bh {
            c.set_bg(lx, y_sky + dy, SiteMat::Ashlar);
        }
    }
    // Interior Chapel architecture (`bg` shattered Pipe Organ, tall lancets & stained Rose Window!).
    c.pipe_organ_bg(ch0 + 104, y_mid + 6, 36, 134, seed ^ 0xC4A9);
    c.rose_window(ch0 + 104, y_mid + 178, 28, SiteMat::SculptedStone, SiteMat::RoseGlass);
    c.lancet_window(ch0 + 44, y_mid + 36, 8, 72, SiteMat::SculptedStone, SiteMat::StainedGlass);
    c.lancet_window(ch1 - 44, y_mid + 84, 8, 72, SiteMat::SculptedStone, SiteMat::StainedGlass);
    // Grand stepped Chancel Staircase climbing 64 cells UP (`y_mid = 768` -> `y_high = 832`) to Great Hall!
    for step in 0..8 {
        let sx0 = 1120 + step * 8;
        let sy = y_mid + (step + 1) * 8;
        c.rect(sx0, y_mid, sx0 + 8, sy, SiteMat::CarvedStone, SiteMat::CarvedStone);
    }
    c.rect(1184, y_mid, ch1, y_high, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.citadel_door(ch0, y_mid, SiteMat::StoneWall);
    // Chapel props & encounters!
    c.spawn(ch0 + 40, y_mid, Spawn::Station("pew"));
    c.spawn(ch0 + 80, y_mid, Spawn::Station("pew"));
    c.spawn(ch0 + 124, y_mid, Spawn::Station("lectern"));
    c.spawn(ch0 + 148, y_mid, Spawn::Station("brazier"));
    c.spawn(ch0 + 28, y_mid, Spawn::Station("stone_urn"));
    c.spawn(ch0 + 96, y_sky - 14, Spawn::Hanging(HangingKind::Lantern, 58));
    c.spawn(ch0 + 68, y_mid, Spawn::Creature("skeleton_mage"));
    c.spawn(ch0 + 132, y_mid, Spawn::Creature("zombie_warlock"));

    // =========================================================================
    // 4. TIER 3 (`y_high = 832`): SOARING GOTHIC GREAT HALL & ROOFTOP INFILTRATION (1200..1760)
    // =========================================================================
    let gh_eave = 1184;
    let gh_peak = 128;
    c.rect(gh0, y_high, gh1, gh_eave, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(gh0 + 12, y_high, gh1 - 12, gh_eave - 8, SiteMat::Air, SiteMat::StoneWall);
    // Exterior stepped flying buttress + weathered timber siege scaffolding climbing
    // from Chapel Rooftop (`y_sky = 1008`) straight up onto the GREAT HALL ROOF (`1184`)!
    c.buttress(gh0 - 2, y_sky, 176, -1, 18, SiteMat::SculptedStone);
    // Vertical timber scaffold masts & diagonal braces in `bg` so platforms look bolted on!
    for &(px, top_y) in &[(gh0 - 44, 1130), (gh0 - 20, gh_eave + 4)] {
        for ly in y_sky..top_y {
            c.set_bg(px, ly, SiteMat::Timber);
            c.set_bg(px + 1, ly, SiteMat::Timber);
        }
    }
    for (py, x_off) in [(1044, 52), (1084, 44), (1124, 36), (1164, 28)] {
        c.platform(gh0 - x_off, gh0 - x_off + 36, py);
    }
    // Gothic stone shoulder pinnacles crowning the Great Hall.
    for px in [gh0 + 6, gh1 - 6] {
        for dy in 0..42 {
            let hw = ((42 - dy) * 7 / 42).max(1);
            for dx in -hw..=hw {
                c.set(px + dx, gh_eave + dy, SiteMat::SculptedStone, SiteMat::SculptedStone);
            }
        }
        for dy in 0..10 {
            c.set_bg(px, gh_eave + 42 + dy, SiteMat::Basalt);
        }
    }
    c.pitched_roof(gh0 - 6, gh1 + 6, gh_eave, gh_peak, 14, SiteMat::Slate, SiteMat::StoneWall, SiteMat::Timber);

    // Two organic curved roof skylight collapses — wide enough to DROP IN from the roof
    // straight onto the playable High Timber Rafters (`y_rafter = 1136`)!
    for &(rcx, rad) in &[(1340i32, 34i32), (1620, 30)] {
        for dx in -rad..=rad {
            let lx = rcx + dx;
            let roof_y = Canvas::roof_underside(gh0 - 6, gh1 + 6, gh_eave, gh_peak, 14, lx);
            let t = dx.abs() as f32 / rad as f32;
            let jag = ((hash(&[seed, 0x640, lx as u64]) % 9) as i32) - 4;
            let drop = (((1.0 - t * t) * 30.0) as i32 + jag).max(4);
            let bot = (roof_y - drop).max(gh_eave - 8);
            for ly in bot..(gh_eave + gh_peak + 16) {
                let rafter = (lx - rcx).abs() > rad - 8 && ly < roof_y + 3 && (lx + ly) % 5 == 0;
                if !rafter {
                    c.set(lx, ly, SiteMat::Air, SiteMat::Air);
                }
            }
        }
        // Fallen rubble mound resting on the Great Hall floor beneath each breach.
        for dx in -22i32..=22 {
            let mh = (10 - dx.abs() * 10 / 23).max(0);
            for dy in 0..mh {
                c.set_fg(rcx + dx, y_high + dy, if (dx + dy) & 3 == 0 { SiteMat::Stone } else { SiteMat::Gravel });
            }
        }
    }

    // Soaring Great Hall nave interior (`bg` fluted columns, stained lancets & grand Rose Window).
    for px in [1292, 1388, 1572, 1668] {
        c.classical_column(px, y_high, gh_eave - y_high - 10, 9, None, true, seed ^ px as u64);
    }
    for (wx, glass) in [
        (1248, SiteMat::LeadedGlass),
        (1340, SiteMat::StainedGlass),
        (1620, SiteMat::StainedGlass),
        (1712, SiteMat::LeadedGlass),
    ] {
        c.lancet_window(wx, y_high + 44, 11, 88, SiteMat::SculptedStone, glass);
    }
    c.rose_window(1480, y_high + 244, 42, SiteMat::SculptedStone, SiteMat::RoseGlass);
    c.bg_niche(1480, y_high + 12, 46, 128, SiteMat::SculptedStone, SiteMat::CryptStone);

    // Royal Throne Dais (`1428..1532`, real Gothic Stone Throne + Braziers + Plate Armor + Gold Tapestries!).
    c.rect(1428, y_high, 1532, y_high + 8, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.rect(1444, y_high + 8, 1516, y_high + 12, SiteMat::SculptedStone, SiteMat::SculptedStone);
    c.spawn(1480, y_high + 12, Spawn::Station("throne"));
    c.spawn(1436, y_high + 8, Spawn::Station("brazier"));
    c.spawn(1524, y_high + 8, Spawn::Station("brazier"));
    c.spawn(1400, y_high, Spawn::Station("armor_stand"));
    c.spawn(1560, y_high, Spawn::Station("armor_stand"));
    c.spawn(1388, y_high + 38, Spawn::Station("tapestry_gold"));
    c.spawn(1572, y_high + 38, Spawn::Station("tapestry_gold"));
    c.spawn(1292, y_high + 38, Spawn::Station("banner_red"));
    c.spawn(1668, y_high + 38, Spawn::Station("banner_red"));
    c.spawn(1456, y_high + 12, Spawn::Chest);

    // Great Hall feast tables, urns & TWO CUTTABLE SWAYING FLAMING IRON WHEEL CHANDELIERS!
    c.spawn(1316, y_high, Spawn::Station("table"));
    c.spawn(1644, y_high, Spawn::Station("table"));
    c.spawn(1284, y_high, Spawn::Station("stone_urn"));
    c.spawn(1676, y_high, Spawn::Station("stone_urn"));
    c.spawn(1368, y_rafter - 2, Spawn::Hanging(HangingKind::Chandelier, 96));
    c.spawn(1592, y_rafter - 2, Spawn::Hanging(HangingKind::Chandelier, 96));

    // Upper Choir Galleries (`y_sky = 1008`) + Catwalk + Playable High Rafters (`y_rafter = 1136`)!
    c.rect(gh0 + 10, y_sky - 8, 1344, y_sky, SiteMat::Ashlar, SiteMat::Ashlar);
    c.rect(1616, y_sky - 8, gh1 - 10, y_sky, SiteMat::Ashlar, SiteMat::Ashlar);
    c.platform(1344, 1616, y_sky - 4);
    // High Timber Rafter beams (`y_rafter = 1136`) directly under the skylights — drop in from the roof
    // and slice the Chandelier chains right over the knights' heads!
    c.platform(1288, 1420, y_rafter);
    c.platform(1540, 1672, y_rafter);
    c.stair_shaft(1216, 1272, y_high, y_sky, SiteMat::StoneWall);
    c.stair_shaft(1288, 1344, y_sky, y_rafter, SiteMat::StoneWall);
    c.spawn(1644, y_sky, Spawn::Station("bookcase"));
    c.spawn(1692, y_sky, Spawn::Station("brazier"));
    c.spawn(1312, y_rafter + 4, Spawn::Chest); // Rooftop-rafter infiltration reward!

    c.citadel_door(gh0, y_high, SiteMat::StoneWall);
    c.citadel_door(gh0, y_sky, SiteMat::StoneWall);

    c.spawn(1372, y_high, Spawn::Creature("armored_skeleton"));
    c.spawn(1592, y_high, Spawn::Creature("skeleton_mage"));
    c.spawn(1480, y_high + 124, Spawn::Creature("chain_wraith"));
    c.spawn(1668, y_sky, Spawn::Creature("skeleton_archer"));

    // =========================================================================
    // 5. TIER 3 (`y_high = 832`): EAST KEEP — ARMORY, WAR COUNCIL & CLOCK-BELL SPIRE (1760..2200)
    // =========================================================================
    c.rect(ek0, y_high, ek1, y_f3, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(ek0 + 10, y_high, ek1 - 10, y_sky - 10, SiteMat::Air, SiteMat::StoneWall);
    c.rect(ek0 + 10, y_sky, ek1 - 10, y_f3 - 10, SiteMat::Air, SiteMat::WoodWall);
    // Cut Great Hall <-> East Keep doors AFTER East Keep walls exist so they are 100% clear!
    c.citadel_door(gh1 - 8, y_high, SiteMat::StoneWall);
    c.citadel_door(gh1 - 8, y_sky, SiteMat::StoneWall);
    c.pitched_roof(ek0 - 4, sp0 + 8, y_f3, 84, 8, SiteMat::Slate, SiteMat::StoneWall, SiteMat::Timber);

    // Ground Floor: Royal Armory (`1768..1976`) & Guard Barracks (`1984..2192`).
    c.rect(1976, y_high, 1986, y_sky - 10, SiteMat::Ashlar, SiteMat::StoneWall);
    c.citadel_door(1976, y_high, SiteMat::StoneWall);
    c.citadel_door(ek1 - 8, y_high, SiteMat::StoneWall);

    c.spawn(1796, y_high, Spawn::Station("armor_stand"));
    c.spawn(1836, y_high, Spawn::Station("weapon_rack"));
    c.spawn(1868, y_high, Spawn::Station("anvil"));
    c.spawn(1952, y_high, Spawn::Station("barrel"));
    c.spawn(1782, y_high, Spawn::Chest);
    c.spawn(1852, y_sky - 12, Spawn::Hanging(HangingKind::Lantern, 44));
    c.spawn(1844, y_high, Spawn::Creature("armored_skeleton"));

    c.spawn(2016, y_high, Spawn::Station("bed"));
    c.spawn(2056, y_high, Spawn::Station("hearth"));
    c.spawn(2092, y_high, Spawn::Station("table"));
    c.spawn(2074, y_high, Spawn::Station("chair"));
    c.spawn(2056, y_high + 38, Spawn::Station("tapestry_gold"));
    c.spawn(2168, y_high, Spawn::Station("crate"));
    c.spawn(2040, y_high, Spawn::Creature("skeleton"));
    c.spawn(2112, y_high, Spawn::Creature("zombie_crimson"));
    c.stair_shaft(2104, 2160, y_high, y_sky, SiteMat::StoneWall);

    // Floor 2 (`y_sky = 1008`): War Council & Alchemist's Scriptorium!
    for px in [1844, 1956, 2068] {
        for ly in y_sky..(y_f3 - 10) {
            for dx in -4..=4 {
                c.set_bg(px + dx, ly, if dx.abs() >= 3 { SiteMat::SculptedStone } else { SiteMat::Ashlar });
            }
        }
    }
    for bx in [1780, 1872, 2108] {
        c.bg_bookshelf(bx, y_sky + 2, bx + 42, y_sky + 78);
    }
    for (wx, glass) in [
        (1820, SiteMat::LeadedGlass),
        (1924, SiteMat::StainedGlass),
        (2020, SiteMat::StainedGlass),
    ] {
        c.lancet_window(wx, y_sky + 28, 8, 66, SiteMat::SculptedStone, glass);
    }
    c.spawn(1800, y_sky, Spawn::Station("bookcase"));
    c.spawn(1864, y_sky, Spawn::Station("war_table"));
    c.spawn(1920, y_sky, Spawn::Station("lectern"));
    c.spawn(1968, y_sky, Spawn::Station("alembic_desk"));
    c.spawn(1896, y_sky + 36, Spawn::Station("tapestry_gold"));
    c.spawn(1896, y_f3 - 12, Spawn::Hanging(HangingKind::Chandelier, 48));
    c.spawn(2128, y_sky, Spawn::Chest);
    c.marker(1920, y_sky + 8, SiteMarkerKind::Lore("citadel_chronicle"));
    c.spawn(1912, y_sky, Spawn::Creature("necromancer"));
    c.spawn(1836, y_sky, Spawn::Creature("skeleton_mage"));

    // TOWERING CLOCK & BELL SPIRE (`1968..2192`, rising to `1496` — 792 cells above the Gatehouse!).
    c.rect(sp0, y_f3 - 10, sp1, y_f4 + 84, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(sp0 + 12, y_f3, sp1 - 12, y_f4 - 10, SiteMat::Air, SiteMat::StoneWall);
    c.rect(sp0 + 12, y_f4, sp1 - 12, y_f4 + 78, SiteMat::Air, SiteMat::Air);
    c.buttress(sp1, y_sky, 240, 1, 16, SiteMat::SculptedStone);
    // Giant broken bronze Clockwork Gears (`bg`) inside the Mechanism Chamber (`y_f3 = 1160`)!
    c.clockwork_gear_bg(sp0 + 82, y_f3 + 64, 34);
    c.clockwork_gear_bg(sp1 - 64, y_f3 + 82, 22);
    c.lancet_window(sp0 + 54, y_f3 + 20, 6, 48, SiteMat::SculptedStone, SiteMat::LeadedGlass);
    c.lancet_window(sp1 - 54, y_f3 + 20, 6, 48, SiteMat::SculptedStone, SiteMat::LeadedGlass);
    // Open arched Belfry Crown (`y_f4 = 1296`) + giant hanging iron bell + corner pinnacles + steep steeple!
    c.citadel_arcade_arch(sp0 + 60, y_f4, 22, 34, 52, 12, y_f4 + 78, SiteMat::Ashlar, SiteMat::SculptedStone);
    c.citadel_arcade_arch(sp1 - 60, y_f4, 22, 34, 52, 12, y_f4 + 78, SiteMat::Ashlar, SiteMat::SculptedStone);
    c.hanging_bell_bg((sp0 + sp1) / 2, y_f4 + 72);
    for px in [sp0 + 4, sp1 - 4] {
        for dy in 0..32 {
            let hw = ((32 - dy) * 5 / 32).max(1);
            for dx in -hw..=hw {
                c.set(px + dx, y_f4 + 78 + dy, SiteMat::SculptedStone, SiteMat::SculptedStone);
            }
        }
    }
    c.pitched_roof(sp0 - 4, sp1 + 4, y_f4 + 78, 118, 10, SiteMat::Slate, SiteMat::StoneWall, SiteMat::Timber);
    // Climbable Heavy Anchor Chain plunging down the center of the Clocktower + staggered stair-shafts!
    c.stair_shaft(2044, 2100, y_sky, y_f3, SiteMat::WoodWall);
    c.stair_shaft_with_headroom(1984, 2040, y_f3, y_f4, 40, SiteMat::StoneWall);
    c.spawn((sp0 + sp1) / 2, y_f4 - 12, Spawn::Hanging(HangingKind::ClimbChain, 128));
    c.spawn(sp0 + 46, y_f4 + 66, Spawn::Hanging(HangingKind::Lantern, 36));
    c.spawn(sp1 - 44, y_f3, Spawn::Station("crate"));
    c.spawn(sp1 - 74, y_f3, Spawn::Creature("skeleton_archer"));
    c.spawn(sp0 + 82, y_f3 + 64, Spawn::Creature("vampire_bat"));
    c.spawn(sp1 - 44, y_f4, Spawn::Chest);
    c.spawn((sp0 + sp1) / 2, y_f4 + 40, Spawn::Creature("chain_wraith"));

    // =========================================================================
    // 6. EAST STEPPED DESCENT & RUINED CLOISTER (2200..2720)
    // =========================================================================
    // Flat threshold east of Barracks door (`2200..2220` at `y_high`), then stepped stone
    // staircase descending 64 cells (`832 -> 768`) onto the mossy Ruined Cloister!
    c.rect(ek1, y_mid - 8, 2220, y_high, SiteMat::Ashlar, SiteMat::Ashlar);
    for step in 0..8 {
        let sx0 = 2220 + step * 8;
        let sy = y_high - (step + 1) * 8;
        c.rect(sx0, y_mid - 8, sx0 + 8, sy, SiteMat::Ashlar, SiteMat::Ashlar);
    }
    c.rect(2284, y_mid - 8, 2560, y_mid, SiteMat::Cobblestone, SiteMat::Ashlar);
    for ax in [2332, 2416, 2496] {
        c.citadel_arcade_arch(ax, y_mid, 34, 56, 82, 14, y_mid + 102, SiteMat::Ashlar, SiteMat::SculptedStone);
    }
    for lx in 2292..2528 {
        let wave = (hash(&[seed, 0xC10, (lx / 10) as u64]) % 12) as i32;
        if wave < 8 {
            for ly in (y_mid + 98)..(y_mid + 108 - wave / 2) {
                c.set_bg(lx, ly, SiteMat::Ashlar);
            }
        }
    }
    c.eerie_statue(2420, y_mid, 2, seed ^ 0xE2);
    c.spawn(2308, y_mid, Spawn::Station("stone_urn"));
    c.spawn(2356, y_mid, Spawn::Station("potted_plant"));
    c.spawn(2456, y_mid, Spawn::Station("brazier"));
    c.spawn(2492, y_mid, Spawn::Station("barrel"));
    c.spawn(2372, y_mid, Spawn::Creature("skeleton"));

    // =========================================================================
    // 7. THE HANGING OUBLIETTE PIT (`384..788`, 352-cell-deep VERTICAL PRISON CHASM!)
    //    Stacked barred cells along both cliff walls, swaying Hanging Iron Cages,
    //    clanking dungeon chains, wall shackles & a giant climbable anchor chain!
    // =========================================================================
    c.vaulted_chamber(384, oub_bot - 16, 788, 688, 14, 34, SiteMat::CryptStone, SiteMat::StoneWall);
    // Open dark vertical shaft sleeve climbing from Barbican Guardroom (`y_low = 704`) right into the Oubliette!
    c.rect(476, 650, 556, y_low, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(488, 544, s1_y, y_low, 36, SiteMat::StoneWall);

    // Stacked prison cell balconies flanking both sides of the deep central chasm (`496..672`)!
    // West cells: `y = 544`, `y = 432`; East cells: `y = 544` (joins Guardroom!), `y = 432`.
    for cy in [s1_y, oub_mid] {
        c.rect(398, cy - 8, 504, cy, SiteMat::CryptStone, SiteMat::CryptStone);
        c.rect(668, cy - 8, 774, cy, SiteMat::CryptStone, SiteMat::CryptStone);
        c.bg_niche(444, cy + 14, 16, 52, SiteMat::SculptedStone, SiteMat::Basalt);
        c.bg_niche(724, cy + 14, 16, 52, SiteMat::SculptedStone, SiteMat::Basalt);
        c.spawn(424, cy + 32, Spawn::Station("shackles"));
        c.spawn(748, cy + 32, Spawn::Station("shackles"));
    }
    // Open dramatic 84-cell-wide central vertical chasm (`544..628`) plunging straight down
    // 340 cells from ceiling to pit floor, flanked by staggered wooden prison ledges so every
    // cell is reachable BOTH by climbing/swinging the central anchor chain AND by ledge-hopping!
    for &(px0, px1, py) in &[
        (504, 556, 364),
        (616, 668, 398),
        (504, 556, 430),
        (616, 668, 466),
        (504, 556, 504),
        (616, 668, 540),
        (504, 556, 540),
        (616, 668, 582),
    ] {
        c.platform(px0, px1, py);
    }
    // Single narrow gallows plank jutting into the chasm at upper tier (`556..616`) with a
    // wide open central drop-gap so cages & the climb chain swing freely through empty air!
    c.platform(556, 582, 540);
    c.platform(590, 616, 430);

    // INTERACTIVE VERLET HANGING CHAINS & IRON CAGES IN THE OUBLIETTE CHASM!!
    // Giant heavy climbable anchor chain plunging 316 cells down the center of the pit (hold W to climb & swing!).
    c.spawn(586, 670, Spawn::Hanging(HangingKind::ClimbChain, 316));
    // Swaying cuttable Hanging Iron Cages & eerie clanking chains!
    c.spawn(532, 668, Spawn::Hanging(HangingKind::Cage, 82));
    c.spawn(640, 668, Spawn::Hanging(HangingKind::Cage, 118));
    c.spawn(554, oub_mid - 10, Spawn::Hanging(HangingKind::Cage, 64));
    c.spawn(618, 668, Spawn::Hanging(HangingKind::Chain, 68));
    c.spawn(516, oub_mid - 10, Spawn::Hanging(HangingKind::Chain, 54));
    c.spawn(652, oub_mid - 10, Spawn::Hanging(HangingKind::Lantern, 46));

    // Oubliette cell loot, props & encounters!
    c.spawn(418, s1_y, Spawn::Station("bed"));
    c.spawn(456, s1_y, Spawn::Station("crate"));
    c.spawn(420, oub_mid, Spawn::Chest);
    c.spawn(462, oub_mid, Spawn::Station("stone_urn"));
    c.spawn(716, oub_mid, Spawn::Station("bed"));
    c.spawn(744, oub_mid, Spawn::Station("crate"));
    c.spawn(456, oub_bot, Spawn::Station("brazier"));
    c.spawn(536, oub_bot, Spawn::Station("stone_urn"));
    c.spawn(460, s1_y, Spawn::Creature("zombie"));
    c.spawn(712, oub_mid, Spawn::Creature("rat_lithe"));
    c.spawn(540, oub_bot, Spawn::Creature("zombie_crimson"));
    c.spawn(636, oub_bot, Spawn::Creature("drowned"));

    // =========================================================================
    // 8. UPPER DUNGEON GUARDHOUSE & PROVISION CELLAR (`776..2060`, stepped `544` & `576`)
    // =========================================================================
    c.vaulted_chamber(776, s1_y - 14, 1368, s1_y + 160, 14, 28, SiteMat::CryptStone, SiteMat::StoneWall);
    c.vaulted_chamber(1356, s1_e - 14, 2060, s1_e + 144, 14, 24, SiteMat::CryptStone, SiteMat::StoneWall);
    // Stepped stone threshold climbing 32 cells from Guardroom (`544`) up to East Cellar (`576`)!
    c.rect(1320, s1_y, 1368, s1_y + 8, SiteMat::CryptStone, SiteMat::CryptStone);
    c.rect(1332, s1_y + 8, 1368, s1_y + 16, SiteMat::CryptStone, SiteMat::CryptStone);
    c.rect(1344, s1_y + 16, 1368, s1_y + 24, SiteMat::CryptStone, SiteMat::CryptStone);
    c.rect(1352, s1_y + 24, 1372, s1_e, SiteMat::CryptStone, SiteMat::CryptStone);
    c.wooden_door(784, s1_y, SiteMat::StoneWall); // Joins Oubliette East mid-gallery!
    c.wooden_door(1360, s1_e, SiteMat::StoneWall);

    // Warden's Mezzanine Balcony inside Guardroom (`1064..1280, y = 616`).
    c.rect(1064, s1_y + 68, 1280, s1_y + 74, SiteMat::Planks, SiteMat::StoneWall);
    c.platform(1024, 1064, s1_y + 36);
    c.platform(1024, 1064, s1_y + 70);
    c.spawn(1168, s1_y + 74, Spawn::Station("war_table"));
    c.spawn(1244, s1_y + 74, Spawn::Chest);
    c.spawn(1112, s1_y + 74, Spawn::Creature("skeleton_archer"));

    // Two surface descents: Chapel Altar Crypt Hatch (`1000..1056`) & East Armory Descent (`1880..1936`)!
    c.rect(988, s1_y + 144, 1068, y_mid, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(1000, 1056, s1_y, y_mid, 36, SiteMat::StoneWall);
    c.rect(1868, s1_e + 128, 1948, y_high, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(1880, 1936, s1_e, y_high, 36, SiteMat::StoneWall);

    c.spawn(884, s1_y, Spawn::Station("armor_stand"));
    c.spawn(924, s1_y, Spawn::Station("weapon_rack"));
    c.spawn(1096, s1_y, Spawn::Station("brazier"));
    c.spawn(1200, s1_y + 28, Spawn::Station("banner_red"));
    c.spawn(956, s1_y + 144, Spawn::Hanging(HangingKind::Chain, 54));
    c.spawn(1140, s1_y, Spawn::Creature("armored_skeleton"));

    for bx in [1448, 1476, 1504] {
        c.spawn(bx, s1_e, Spawn::Station("barrel"));
    }
    c.spawn(1576, s1_e, Spawn::Station("crate"));
    c.spawn(1616, s1_e, Spawn::Prop("tnt_barrel"));
    c.spawn(1960, s1_e, Spawn::Station("alembic_desk"));
    c.spawn(1540, s1_e + 128, Spawn::Hanging(HangingKind::Lantern, 44));
    c.spawn(1564, s1_e, Spawn::Creature("zombie_warlock"));
    c.spawn(1956, s1_e, Spawn::Creature("skeleton"));

    // =========================================================================
    // 9. SOARING DROWNED CISTERN & SPLIT-LEVEL SPIDER CATACOMB (`772..2108`, `y = 328`)
    // =========================================================================
    c.vaulted_chamber(772, oub_bot - 56, 1512, oub_bot + 196, 14, 44, SiteMat::CryptStone, SiteMat::StoneWall);
    c.vaulted_chamber(1500, oub_bot - 14, 2108, s2_hi + 108, 14, 26, SiteMat::CryptStone, SiteMat::StoneWall);
    c.rect(1580, s2_hi - 8, 2064, s2_hi, SiteMat::CryptStone, SiteMat::CryptStone);

    // Flood the Grand Cistern basin (`786..1498`, water `284..320` = 36 cells deep!).
    c.rect(786, oub_bot - 44, 1498, oub_bot - 8, SiteMat::Water, SiteMat::StoneWall);
    c.rect(786, oub_bot - 44, 824, oub_bot, SiteMat::CryptStone, SiteMat::CryptStone);
    c.rect(1460, oub_bot - 44, 1498, oub_bot, SiteMat::CryptStone, SiteMat::CryptStone);
    for px in [956, 1140, 1324] {
        c.rect(px - 18, oub_bot - 44, px + 18, oub_bot, SiteMat::CryptStone, SiteMat::CryptStone);
        c.classical_column(px, oub_bot, 160, 9, None, true, seed ^ px as u64);
    }
    for ax in [868, 1048, 1232, 1412] {
        c.citadel_arcade_arch(ax, oub_bot, 68, 100, 148, 16, oub_bot + 178, SiteMat::CryptStone, SiteMat::SculptedStone);
    }
    c.platform(824, 938, oub_bot - 4);
    c.platform(974, 1122, oub_bot - 4);
    c.platform(1158, 1306, oub_bot - 4);
    c.platform(1342, 1460, oub_bot - 4);
    c.rect(1028, oub_bot - 44, 1068, oub_bot - 36, SiteMat::CarvedStone, SiteMat::StoneWall);
    c.spawn(1048, oub_bot - 36, Spawn::Chest);
    // Swaying lanterns & dangling chains hanging down over the Cistern catwalks!
    c.spawn(884, oub_bot + 168, Spawn::Hanging(HangingKind::Lantern, 74));
    c.spawn(1232, oub_bot + 168, Spawn::Hanging(HangingKind::Lantern, 78));
    c.spawn(1048, oub_bot + 168, Spawn::Hanging(HangingKind::Chain, 84));
    c.spawn(1408, oub_bot + 168, Spawn::Hanging(HangingKind::Chain, 76));

    c.wooden_door(776, oub_bot, SiteMat::StoneWall); // Joins Oubliette bottom!
    c.wooden_door(1504, oub_bot, SiteMat::StoneWall);

    // East descent from Provision Cellar (`s1_e = 576`) -> Upper Catacomb (`s2_hi = 424`) + weaving shafts!
    c.rect(1684, s2_hi + 92, 1764, s1_e, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(1696, 1752, s2_hi, s1_e, 36, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(1592, 1648, oub_bot, s2_hi, 36, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(1920, 1976, oub_bot, s2_hi, 36, SiteMat::StoneWall);

    c.cave_intrusion(seed ^ 0xF1, 1844, s2_hi + 92, 36, 22, SiteMat::Stone);
    c.cave_intrusion(seed ^ 0xF2, 2094, oub_bot + 56, 24, 38, SiteMat::Stone);
    c.spawn(1048, oub_bot + 6, Spawn::Creature("drowned"));
    c.spawn(1232, oub_bot - 24, Spawn::Creature("cave_eel"));
    c.spawn(1368, oub_bot + 6, Spawn::Creature("drowned"));
    c.spawn(1760, oub_bot, Spawn::Creature("spider"));
    c.spawn(1844, s2_hi, Spawn::Creature("skeleton_mage"));
    c.spawn(1800, s2_hi, Spawn::Station("stone_urn"));
    c.spawn(2020, s2_hi, Spawn::Chest);

    // =========================================================================
    // 10. LORD COMMANDER'S CATHEDRAL TOMB & ROYAL RELIQUARY (`576..2144`, `y = 64`)
    // =========================================================================
    c.vaulted_chamber(576, s3_w - 14, 1032, s3_w + 144, 14, 24, SiteMat::CryptStone, SiteMat::StoneWall);
    c.vaulted_chamber(1020, s3_y - 16, 1816, s3_y + 236, 16, 54, SiteMat::CryptStone, SiteMat::StoneWall);
    c.vaulted_chamber(1804, s3_y - 14, 2144, s3_y + 156, 14, 26, SiteMat::CryptStone, SiteMat::StoneWall);

    // Ceremonial stepped descent (`s3_w = 96` -> `s3_y = 64`) into the Boss Cathedral!
    c.rect(972, s3_y, 1024, s3_w, SiteMat::CryptStone, SiteMat::CryptStone);
    c.rect_fg(984, s3_y + 24, 1032, s3_w + 64, SiteMat::Air);
    c.rect_fg(996, s3_y + 16, 1032, s3_y + 24, SiteMat::Air);
    c.rect_fg(1008, s3_y + 8, 1032, s3_y + 16, SiteMat::Air);
    c.rect_fg(1016, s3_y, 1032, s3_y + 8, SiteMat::Air);
    c.wooden_door(1024, s3_y, SiteMat::StoneWall);
    c.wooden_door(1808, s3_y, SiteMat::StoneWall);

    // Two DRY stone-sleeved descents: from Oubliette Bottom (`684..740`) & East Catacomb (`2000..2056`)!
    c.rect(672, s3_w + 128, 752, oub_bot, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(684, 740, s3_w, oub_bot, 36, SiteMat::StoneWall);
    c.rect(1988, s3_y + 140, 2068, oub_bot, SiteMat::CryptStone, SiteMat::StoneWall);
    c.stair_shaft_with_headroom(2000, 2056, s3_y, oub_bot, 36, SiteMat::StoneWall);

    for nx in [628, 792, 868] {
        c.bg_niche(nx, s3_w + 18, 16, 56, SiteMat::SculptedStone, SiteMat::Obsidian);
    }
    c.spawn(616, s3_w, Spawn::Station("brazier"));
    c.spawn(832, s3_w, Spawn::Station("stone_urn"));
    c.spawn(860, s3_w, Spawn::Station("armor_stand"));
    c.spawn(768, s3_w, Spawn::Creature("armored_skeleton"));
    c.spawn(920, s3_w, Spawn::Creature("necromancer"));

    // Grand Cathedral Tomb Arena (`1036..1800` — Fallen Templar boss + cuttable Chandeliers!).
    for px in [1144, 1264, 1572, 1692] {
        c.classical_column(px, s3_y, 198, 10, None, true, seed ^ (px as u64 + 7));
    }
    c.rect(1036, s3_y + 92, 1172, s3_y + 98, SiteMat::Ashlar, SiteMat::Ashlar);
    c.rect(1664, s3_y + 92, 1800, s3_y + 98, SiteMat::Ashlar, SiteMat::Ashlar);
    c.platform(1172, 1212, s3_y + 46);
    c.platform(1172, 1212, s3_y + 92);
    c.platform(1624, 1664, s3_y + 46);
    c.platform(1624, 1664, s3_y + 92);
    c.rect(1356, s3_y, 1480, s3_y + 8, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.bg_niche(1418, s3_y + 10, 52, 144, SiteMat::SculptedStone, SiteMat::Obsidian);
    c.eerie_statue(1418, s3_y + 8, 2, seed ^ 0xF9);
    for cx_c in [1072, 1764] {
        for dy in 0..20 {
            for dx in -(4 - dy / 5)..=(4 - dy / 5) {
                c.set_bg(cx_c + dx, s3_y + dy, SiteMat::Crystal);
            }
        }
    }
    // Two cuttable flaming Wheel Chandeliers right over the boss arena!
    c.spawn(1284, s3_y + 216, Spawn::Hanging(HangingKind::Chandelier, 82));
    c.spawn(1552, s3_y + 216, Spawn::Hanging(HangingKind::Chandelier, 82));
    c.spawn(1204, s3_y + 38, Spawn::Station("tapestry_gold"));
    c.spawn(1632, s3_y + 38, Spawn::Station("tapestry_gold"));
    c.spawn(1332, s3_y, Spawn::Station("brazier"));
    c.spawn(1504, s3_y, Spawn::Station("brazier"));
    c.spawn(1100, s3_y, Spawn::Station("stone_urn"));
    c.spawn(1736, s3_y, Spawn::Station("stone_urn"));
    c.spawn(1418, s3_y + 12, Spawn::Creature("fallen_templar"));

    // East Royal Reliquary Vault (`1820..2130`).
    c.spawn(1856, s3_y, Spawn::Station("brazier"));
    c.spawn(1896, s3_y, Spawn::Chest);
    c.spawn(1936, s3_y, Spawn::Station("arcane_altar"));
    c.spawn(1972, s3_y, Spawn::Chest);
    c.spawn(2092, s3_y, Spawn::Station("armor_stand"));
    c.spawn(1924, s3_y + 36, Spawn::Station("tapestry_gold"));
    c.marker(1936, s3_y + 8, SiteMarkerKind::Lore("citadel_vault_edict"));
    c.spawn(2068, s3_y, Spawn::Creature("armored_skeleton"));

    // Organic weathering (collapse kept above the highest spire eave so walkable
    // battlements, sky-bridge, rooftops & doors stay clean!).
    c.weather(
        seed,
        Weather { collapse: 0.12, collapse_y0: y_f4 + 60, wear: 0.48, erode: 0.28, moss: 0.36, vines: 0.06, glow_vines: true, webs: 0.24, charred: false },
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

    // 2b. Sprawling Ruined Citadels (2,720×1,408 Stormveil-style Gothic hilltop
    //     fortresses with two-tier battlements, vaulted Great Hall, towering Bell
    //     Spire & 3 deep subterranean strata!). Placed preferentially on the opposite
    //     side of spawn from the Haunted Manor so small/medium/large worlds ALL host both!
    let citadel_target = (ctx.scale.count * 1.2).round().clamp(1.0, 2.0) as usize;
    let mut citadels = 0;
    let margin_c = 1400;
    let manor_side = out.iter().find(|s| s.kind == SiteKind::HauntedMansion).map(|s| (s.anchor.0 - ctx.mid).signum());
    if ctx.width - 2 * (ctx.ocean_w + margin_c) > 300 {
        for pass in 0..2 {
            for _ in 0..citadel_target * 260 {
                if citadels >= citadel_target {
                    break;
                }
                let x = pick_i32(&mut rng, ctx.ocean_w + margin_c, ctx.width - ctx.ocean_w - margin_c);
                if (x - ctx.mid).abs() < 1900 {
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
                if dry(x - 1340, x + 1340) && flat_enough(x, 1280, 175) && clear(x, 1360, 160, &out) {
                    out.push(build_ruined_citadel(ctx.seed ^ hash(&[0x317, citadels as u64]), x, &at));
                    citadels += 1;
                }
            }
        }
        if citadels == 0 {
            for x in (ctx.ocean_w + margin_c..ctx.width - ctx.ocean_w - margin_c).step_by(64) {
                if (x - ctx.mid).abs() < 1200 {
                    continue;
                }
                if ctx.biomes[x as usize] == Biome::Ocean {
                    continue;
                }
                if dry(x - 900, x + 900) && flat_enough(x, 1100, 260) && clear(x, 1320, 40, &out) {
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
                if (x - ctx.mid).abs() < 1100 || ctx.biomes[x as usize] == Biome::Ocean {
                    continue;
                }
                if clear(x, 1360, 40, &out) && flat_enough(x, 1000, 320) && ctx.water[x as usize] == 0 {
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

    /// Coarse 8×8-block player reachability BFS: verifies that a 16×40 player
    /// (walking, opening wooden doors, climbing platforms/stairs, jumping up
    /// to 56 cells = 7 blocks) starting outside the West Courtyard can enter
    /// the Haunted Manor and reach EVERY main room, upper floor, AND all 4
    /// subterranean dungeon strata down to the Dread Cathedral WITHOUT mining!
    #[test]
    fn haunted_manor_is_enterable_and_fully_reachable_without_mining() {
        let flat = |_: i32| 4608;
        let site = build_haunted_mansion(1, 4096, &flat);
        assert_every_door_is_passable_on_both_sides(&site, "Haunted Manor");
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
            ("Stratum 5 Deep Mine Central Haulage", 1300, 48),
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
        let flat = |_: i32| 4608;
        let site = build_ruined_citadel(1, 4096, &flat);
        assert_every_door_is_passable_on_both_sides(&site, "Ruined Citadel");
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

        let start = (8usize, (704 / 8) as usize); // Tier 1 West Siege Causeway approach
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
            ("Tier 1 West Causeway", 200, 704),
            ("Tier 1 Barbican Guardroom", 496, 704),
            ("Barbican Upper Watchroom", 512, 856),
            ("Barbican Ballista Roof", 512, 968),
            ("Tier 2 Mid Bailey Courtyard", 760, 768),
            ("High Sky-Bridge West", 684, 1008),
            ("High Sky-Bridge East", 900, 1008),
            ("Chapel Rooftop Walk", 1080, 1008),
            ("Tier 2 Ruined Castle Chapel", 1040, 768),
            ("Tier 3 Great Hall West Nave", 1320, 832),
            ("Tier 3 Great Hall Throne Dais", 1480, 844),
            ("Tier 3 Great Hall East Nave", 1640, 832),
            ("Great Hall West Choir Gallery", 1296, 1008),
            ("Great Hall East Choir Gallery", 1664, 1008),
            ("Great Hall Rooftop Infiltration Rafters", 1340, 1140),
            ("Tier 3 East Keep Armory", 1840, 832),
            ("Tier 3 East Keep Barracks", 2060, 832),
            ("War Council & Scriptorium", 1920, 1008),
            ("Clockwork Mechanism Chamber", 2080, 1160),
            ("High Belfry Crown", 2080, 1296),
            ("East Ruined Cloister", 2360, 768),
            ("Oubliette Pit Upper Cell", 448, 544),
            ("Oubliette Pit Mid Cell", 448, 432),
            ("Oubliette Pit Abyssal Floor", 584, 328),
            ("Dungeon Guardroom", 1100, 544),
            ("Warden Mezzanine", 1168, 618),
            ("East Provision Cellar", 1600, 576),
            ("Soaring Drowned Cistern Catwalk", 1140, 328),
            ("East Lower Spider Aqueduct", 1760, 328),
            ("East Upper Ossuary Catwalk", 1844, 424),
            ("West Ceremonial Ossuary", 768, 96),
            ("Cathedral Tomb Arena (Fallen Templar)", 1418, 72),
            ("Tomb West Balcony", 1100, 162),
            ("Tomb East Balcony", 1732, 162),
            ("East Royal Reliquary Vault", 1936, 64),
        ];
        for (name, lx, ly) in checkpoints {
            let (cx, cy) = ((lx / 8) as usize, (ly / 8) as usize);
            let ok = (cx.saturating_sub(3)..=(cx + 3).min(bw - 1))
                .any(|x| (cy.saturating_sub(2)..=(cy + 3).min(bh - 1)).any(|y| seen[y * bw + x]));
            assert!(ok, "Ruined Citadel `{name}` at ({lx},{ly}) is NOT reachable without mining!");
        }
    }

    #[test]
    fn small_worlds_place_both_haunted_manor_and_ruined_citadel() {
        for seed in 1..=3 {
            let plan = crate::plan::WorldPlan::new(seed, crate::plan::Preset::Small);
            let manor = plan.sites.list.iter().find(|s| s.kind == SiteKind::HauntedMansion);
            let citadel = plan.sites.list.iter().find(|s| s.kind == SiteKind::RuinedCitadel);
            assert!(manor.is_some(), "seed {seed} small world missing HauntedMansion");
            assert!(citadel.is_some(), "seed {seed} small world missing RuinedCitadel");
            let (m, c) = (manor.unwrap(), citadel.unwrap());
            // Ensure no horizontal overlap between the two flagship mega-dungeons.
            assert!(c.x0 >= m.x0 + m.w || m.x0 >= c.x0 + c.w, "seed {seed}: manor {:?} overlaps citadel {:?}", m.bbox(), c.bbox());
            eprintln!("seed {seed}: manor={:?} citadel={:?}", m.bbox(), c.bbox());
        }
    }
}
