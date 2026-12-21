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

use crate::Spawn;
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
            Self::AncientColonnade => "ancient_colonnade",
            Self::FallenMonolith => "fallen_monolith",
            Self::Watchtower => "watchtower",
            Self::BrokenBridge => "broken_bridge",
            Self::SunkenColonnade => "sunken_colonnade",
        }
    }

    pub fn is_landmark(self) -> bool {
        matches!(self, Self::Sanctuary | Self::Undertower | Self::HauntedMansion | Self::SunkenColonnade | Self::AncientColonnade | Self::Watchtower)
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
// 3. FLAGSHIP MEGA-SITE: THE SPRAWLING HAUNTED MANOR (~1,840 × 840 cells!)
//    Elden Ring / BG3 / Spencer Mansion scale: asymmetrical gothic estate
//    with 18+ varied dark rooms, long pitch-black corridors, towering crooked
//    bell spire, colossal dark ballroom, two-story library, collapsed east
//    conservatory, trapped oubliette, flooded undercroft cisterns, cave-
//    breached ossuary, an Elden Ring looping well-shaft shortcut, and a
//    620×185 subterranean Dread Sanctum built over ancient Númenórean columns!
// ---------------------------------------------------------------------------

fn build_haunted_mansion(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 1840;
    let h = 840;
    let ground = surface(cx);
    // Ground floor sits 365 cells above canvas bottom so TWO full subterranean
    // catacomb tiers fit comfortably underneath, while 475 cells rise above
    // for the crooked bell spire and soaring dark-slate attic gables!
    let y_g = 365;
    let x0 = cx - w / 2;
    let y0 = ground - y_g;
    let mut c = Canvas::new(x0, y0, w, h);

    // Macro horizontal layout (intentionally asymmetrical!):
    //   Outer West Courtyard & Well:      24 .. 248
    //   West Gatehouse & Crooked Spire:  248 .. 420   (rises to y_g + 445!)
    //   Long Dark West Corridor / Gallery:420 .. 740  (2 tiers: dark corridor + portrait gallery)
    //   Grand Dark Foyer:                740 .. 985   (tall vaulted hall + grand stairs)
    //   Great Dark Ballroom + Library:   985 .. 1380  (395-wide combat arena + 2-story library above!)
    //   Servants' Wing & Kitchen:       1380 .. 1590  (cramped dark halls + stairs down to cellars)
    //   Collapsed East Conservatory:    1590 .. 1808  (broken ribs open to sky, overgrown!)
    let (cw0, _cw1) = (24, 248);
    let (sp0, sp1) = (248, 420);
    let (co0, co1) = (420, 740);
    let (fo0, fo1) = (740, 985);
    let (ba0, ba1) = (985, 1380);
    let (sv0, sv1) = (1380, 1590);
    let (cn0, cn1) = (1590, 1808);

    // Solid terraced foundation supporting the whole estate into rolling terrain.
    c.foundation(cw0, cn1, y_g, SiteMat::CryptStone, surface);
    // Subterranean bedrock shell so all cellars/catacombs are encased in heavy
    // ancient masonry even if rolling terrain dips slightly.
    c.rect(240, 14, 1610, y_g - 2, SiteMat::Stone, SiteMat::Stone);

    // =========================================================================
    // OUTER WEST DEAD COURTYARD & LOOPING WELL SHORTCUT (24..248)
    // =========================================================================
    // Clear sky above courtyard floor so hills don't bury the approach.
    c.rect(cw0, y_g, sp0, y_g + 160, SiteMat::Air, SiteMat::Keep);
    c.rect(cw0, y_g - 6, sp0, y_g, SiteMat::Cobblestone, SiteMat::CryptStone);
    // Crumbling outer wrought-stone gate piers + low broken garden wall.
    c.rect(cw0 + 8, y_g, cw0 + 26, y_g + 76, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.battlement(cw0 + 6, cw0 + 28, y_g + 76, 6, 4, 8, SiteMat::CarvedStone);
    c.rect(cw0 + 26, y_g, cw0 + 96, y_g + 20, SiteMat::Cobblestone, SiteMat::Keep);
    // Broken classical sentinel monument standing guard in the dead courtyard.
    c.broken_statue(cw0 + 64, y_g, 72, seed ^ 0x10);
    // The Abandoned Courtyard Well (x: 138..182): drops straight down 320 cells
    // to the Deep Ossuary behind a breakable CrackedStone shortcut seal!
    let well_cx = 160;
    c.rect(well_cx - 22, y_g, well_cx - 14, y_g + 18, SiteMat::Cobblestone, SiteMat::Cobblestone);
    c.rect(well_cx + 14, y_g, well_cx + 22, y_g + 18, SiteMat::Cobblestone, SiteMat::Cobblestone);
    c.rect_bg(well_cx - 22, y_g + 46, well_cx + 22, y_g + 54, SiteMat::Timber);
    c.rect_bg(well_cx - 18, y_g + 18, well_cx - 14, y_g + 48, SiteMat::Timber);
    c.rect_bg(well_cx + 14, y_g + 18, well_cx + 18, y_g + 48, SiteMat::Timber);
    // Vertical stone well shaft descending from surface courtyard down to Tier 2 catacombs!
    c.rect(well_cx - 22, 40, well_cx + 22, y_g, SiteMat::CryptStone, SiteMat::StoneWall);
    c.rect(well_cx - 14, 48, well_cx + 14, y_g + 18, SiteMat::Air, SiteMat::StoneWall);
    // Climbable rotten plank ledges down the well shaft.
    for sy in (78..y_g - 20).step_by(44) {
        if (sy / 44) % 2 == 0 {
            c.platform(well_cx - 14, well_cx + 2, sy);
        } else {
            c.platform(well_cx - 2, well_cx + 14, sy);
        }
    }
    // Thin cracked stone seal at the top & bottom of the well — Elden Ring shortcut!
    c.rect_fg(well_cx - 14, y_g - 6, well_cx + 14, y_g, SiteMat::CrackedStone);

    // =========================================================================
    // SUBTERRANEAN TIER 1: OUBLIETTE, FLOODED CISTERN & WINE CELLARS (y_g-155..y_g)
    // =========================================================================
    let t1_y0 = y_g - 150;
    let t1_y1 = y_g + 2;

    // 1A. West Oubliette Pit (410..670) — directly under the trapped dark corridor!
    c.vaulted_chamber(408, t1_y0, 678, t1_y1, 10, 18, SiteMat::CryptStone, SiteMat::StoneWall);
    // Spiked bone pit in the center; breakable east wall lets trapped players escape into the Cistern!
    for lx in 478..582 {
        if (lx % 6) < 4 {
            c.set_fg(lx, t1_y0 + 10, SiteMat::Spikes);
            if (lx % 6) == 1 || (lx % 6) == 2 {
                c.set_fg(lx, t1_y0 + 11, SiteMat::Spikes);
                c.set_fg(lx, t1_y0 + 12, SiteMat::Spikes);
            }
        }
    }
    c.platform(426, 474, t1_y0 + 54);
    c.platform(586, 660, t1_y0 + 54);
    c.rect_fg(666, t1_y0 + 12, 682, t1_y0 + 62, SiteMat::CrackedStone);
    c.spawn(618, t1_y0 + 12, Spawn::Creature("skeleton"));
    c.spawn(444, t1_y0 + 12, Spawn::Chest);

    // 1B. Central Flooded Undercroft Cistern (678..1260, 582 wide × 130 tall!)
    c.vaulted_chamber(672, t1_y0, 1264, t1_y1, 10, 24, SiteMat::CryptStone, SiteMat::StoneWall);
    // Re-apply breakable oubliette wall on west side of cistern.
    c.rect_fg(668, t1_y0 + 12, 684, t1_y0 + 62, SiteMat::CrackedStone);
    for px in [770, 880, 990, 1100, 1190] {
        c.classical_column(px, t1_y0 + 10, 118, 6, None, true, seed ^ px as u64);
    }
    // Waist-deep dark cistern water + rotten wooden catwalks & half-submerged debris!
    let cis_water = t1_y0 + 48;
    for ly in (t1_y0 + 10)..cis_water {
        for lx in 684..1252 {
            if c.get_fg(lx, ly) == SiteMat::Air {
                c.set_fg(lx, ly, SiteMat::Water);
            }
        }
    }
    c.platform(700, 850, cis_water + 14);
    c.platform(900, 1060, cis_water + 18);
    c.platform(1105, 1245, cis_water + 14);
    // Cracked drain plug on the cistern floor (break it to flood/drain down into the Ossuary!).
    c.rect_fg(820, t1_y0, 852, t1_y0 + 11, SiteMat::CrackedStone);
    c.spawn(790, t1_y0 + 14, Spawn::Creature("drowned"));
    c.spawn(1020, t1_y0 + 14, Spawn::Creature("drowned"));
    c.spawn(1140, t1_y0 + 22, Spawn::Creature("cave_eel"));
    c.spawn(960, t1_y0 + 12, Spawn::Chest);

    // 1C. East Wine & Alchemy Cellars (1256..1604) — stair entrance from Servants' Hall!
    c.vaulted_chamber(1254, t1_y0, 1604, t1_y1, 10, 18, SiteMat::CryptStone, SiteMat::StoneWall);
    c.pointed_arch_cut(1262, t1_y0 + 52, 14, 38, 56, SiteMat::StoneWall);
    c.rect(1254, t1_y0 + 10, 1296, t1_y0 + 52, SiteMat::CryptStone, SiteMat::StoneWall);
    // Oil puddles on cellar floor (tactile hazard if you swing fire/torch carelessly!).
    for lx in 1340..1410 {
        for ly in (t1_y0 + 10)..(t1_y0 + 15) {
            c.set_fg(lx, ly, SiteMat::Oil);
        }
    }
    c.bg_niche(1370, t1_y0 + 14, 16, 48, SiteMat::CryptStone, SiteMat::Basalt);
    c.bg_niche(1460, t1_y0 + 14, 16, 48, SiteMat::CryptStone, SiteMat::Basalt);
    c.spawn(1360, t1_y0 + 16, Spawn::Creature("zombie"));
    c.spawn(1440, t1_y0 + 12, Spawn::Creature("rat_lithe"));
    c.spawn(1490, t1_y0 + 12, Spawn::Creature("rat_lithe"));
    c.spawn(1555, t1_y0 + 12, Spawn::Prop("candle"));
    // Stairwell descending from East Cellar into Deep Catacombs Tier 2!
    c.rect_fg(1470, t1_y0 - 4, 1544, t1_y0 + 14, SiteMat::Air);

    // =========================================================================
    // SUBTERRANEAN TIER 2: CAVE-BREACHED OSSUARY & GREAT DREAD SANCTUM (20..t1_y0)
    // =========================================================================
    let t2_y0 = 22;
    let t2_y1 = t1_y0 + 6;

    // 2A. Cave-Breached Ossuary Tunnel (220..810) — links to the Courtyard Well shortcut!
    c.vaulted_chamber(220, t2_y0 + 20, 815, t2_y1 - 14, 10, 22, SiteMat::CryptStone, SiteMat::StoneWall);
    // Connect Well Shaft (well_cx = 160) to Ossuary behind a breakable CrackedStone wall!
    c.rect(well_cx + 12, t2_y0 + 30, 234, t2_y0 + 84, SiteMat::Air, SiteMat::StoneWall);
    c.rect_fg(216, t2_y0 + 30, 232, t2_y0 + 84, SiteMat::CrackedStone);
    // Natural cave rock & dirt smashing organically into the ossuary walls & roof!
    c.cave_intrusion(seed ^ 0xA1, 410, t2_y1 - 22, 46, 26, SiteMat::Stone);
    c.cave_intrusion(seed ^ 0xA2, 570, t2_y0 + 26, 38, 22, SiteMat::Dirt);
    c.cave_intrusion(seed ^ 0xA3, 680, t2_y1 - 18, 42, 24, SiteMat::Stone);
    for nx in [290, 360, 490, 620, 740] {
        c.bg_niche(nx, t2_y0 + 34, 14, 46, SiteMat::CryptStone, SiteMat::Basalt);
    }
    c.spawn(340, t2_y0 + 32, Spawn::Creature("zombie_crimson"));
    c.spawn(520, t2_y0 + 32, Spawn::Creature("necromancer"));
    c.spawn(690, t2_y0 + 32, Spawn::Creature("skeleton_archer"));
    c.spawn(265, t2_y0 + 32, Spawn::Chest);
    c.marker(450, t2_y0 + 36, SiteMarkerKind::Lore("mansion_ossuary"));

    // 2B. THE GREAT DREAD SANCTUM — COLOSSAL BOSS CATHEDRAL (805..1560, 755×195!)
    // Built over ANCIENT FLUTED NÚMENÓREAN COLUMNS (quiet lore hint!).
    c.vaulted_chamber(805, t2_y0, 1565, t2_y1 + 6, 12, 34, SiteMat::CryptStone, SiteMat::StoneWall);
    // Archway linking Ossuary → Great Dread Sanctum.
    c.pointed_arch_cut(811, t2_y0 + 30, 16, 44, 68, SiteMat::StoneWall);
    c.stair_run(816, t2_y0 + 30, 868, t2_y0 + 12, SiteMat::CarvedStone);
    // Stairwell coming down from East Wine Cellar into the east balcony of the Sanctum!
    c.stair_run(1468, t1_y0 + 10, 1538, t2_y0 + 78, SiteMat::CryptStone);
    c.platform(1400, 1548, t2_y0 + 76);

    // Towering ancient fluted columns lining the subterranean cathedral!
    for px in [910, 1020, 1130, 1240, 1350] {
        c.classical_column(px, t2_y0 + 12, t2_y1 - t2_y0 - 24, 9, None, true, seed ^ px as u64);
    }
    // Spacious combat balconies for pogoing, dodging & grappling against the Dread Knight!
    c.platform(930, 1070, t2_y0 + 72);
    c.platform(1190, 1330, t2_y0 + 72);
    c.platform(1050, 1210, t2_y0 + 122);
    // Stepped ancient altar dais at the boss end.
    c.rect(1080, t2_y0 + 12, 1220, t2_y0 + 20, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.rect(1110, t2_y0 + 20, 1190, t2_y0 + 26, SiteMat::CarvedStone, SiteMat::CarvedStone);
    // Hidden reliquary vault behind `FalseWall` on the far east wall!
    c.vaulted_chamber(1555, t2_y0 + 12, 1645, t2_y0 + 84, 8, 12, SiteMat::CryptStone, SiteMat::StoneWall);
    c.rect_fg(1553, t2_y0 + 20, 1568, t2_y0 + 72, SiteMat::FalseWall);
    c.spawn(1600, t2_y0 + 22, Spawn::Chest);
    c.spawn(1622, t2_y0 + 22, Spawn::Chest);

    // Boss & scarce eerie lighting (ONLY two lone candles framing the dais!).
    c.spawn(1150, t2_y0 + 28, Spawn::Creature("dread_knight"));
    c.spawn(1070, t2_y0 + 14, Spawn::Prop("candle"));
    c.spawn(1230, t2_y0 + 14, Spawn::Prop("candle"));
    c.spawn(1150, t2_y0 + 28, Spawn::Chest);
    c.marker(1150, t2_y0 + 32, SiteMarkerKind::Lore("mansion_dread_sanctum"));

    // =========================================================================
    // ABOVE GROUND — FLOOR 1 (y_g .. y_g + 168)
    // =========================================================================
    let f2_y = y_g + 164;

    // 3A. West Gatehouse & Crooked Bell-Spire (248..420, soaring to y_g + 435!)
    let spire_top = y_g + 382;
    c.vaulted_chamber(sp0, y_g - 4, sp1, spire_top, 11, 20, SiteMat::CryptStone, SiteMat::StoneWall);
    c.buttress(sp0 - 1, y_g, 190, -1, 22, SiteMat::CarvedStone);
    // Steep dark gothic spire roof (Slate!) crowning the west tower asymmetrically!
    c.pitched_roof(sp0 - 2, sp1 + 2, spire_top - 6, 84, 5, SiteMat::Slate, SiteMat::StoneWall, SiteMat::Timber);
    // Tall arched entrance from the dead courtyard (58 cells tall!).
    c.pointed_arch_cut(sp0 + 5, y_g, 14, 40, 58, SiteMat::Keep);
    // Vertical Bell-Tower interior shaft: staggered rotten landings & narrow moonlit slits!
    for (i, ly) in (y_g + 56..spire_top - 24).step_by(52).enumerate() {
        if i % 2 == 0 {
            c.platform(sp0 + 12, (sp0 + sp1) / 2 + 16, ly);
        } else {
            c.platform((sp0 + sp1) / 2 - 16, sp1 - 12, ly);
        }
    }
    c.lancet_window((sp0 + sp1) / 2, y_g + 112, 4, 42, SiteMat::CarvedStone, SiteMat::LeadedGlass);
    c.lancet_window((sp0 + sp1) / 2, y_g + 224, 5, 48, SiteMat::CarvedStone, SiteMat::LeadedGlass);
    c.lancet_window((sp0 + sp1) / 2, y_g + 312, 6, 44, SiteMat::CarvedStone, SiteMat::RoseGlass);
    // Connect spire 2nd level directly to Upper Portrait Gallery!
    c.pointed_arch_cut(sp1 - 5, f2_y, 12, 34, 52, SiteMat::StoneWall);
    c.spawn(sp0 + 38, y_g, Spawn::Prop("candle")); // lone welcoming dying flame
    c.spawn((sp0 + sp1) / 2, y_g + 230, Spawn::Creature("chain_wraith"));
    c.spawn((sp0 + sp1) / 2, spire_top - 28, Spawn::Chest);
    c.marker(sp0 + 52, y_g + 4, SiteMarkerKind::Lore("mansion_gatehouse"));

    // 3B. Long Pitch-Dark West Corridor (420..740, low eerie ceiling y_g..y_g+74!)
    //     + Dark Storage/Servants' Mezzanine room above it (y_g+74..f2_y)
    let corr_top = y_g + 76;
    c.vaulted_chamber(co0 - 4, y_g - 4, co1 + 4, corr_top, 8, 12, SiteMat::CryptStone, SiteMat::StoneWall);
    // Cleanly open doorway from West Gatehouse into the Long Dark Corridor!
    c.pointed_arch_cut(co0, y_g, 14, 38, 56, SiteMat::StoneWall);
    // Haunted portrait/armor alcoves along the pitch-black hallway.
    for nx in [485, 555, 625, 690] {
        c.bg_niche(nx, y_g + 8, 12, 44, SiteMat::CryptStone, SiteMat::WoodWall);
    }
    // TRAP FLOOR: weak CrackedStone slabs over the Oubliette Pit below!
    c.rect_fg(512, y_g - 10, 548, y_g, SiteMat::CrackedStone);
    // Dark cramped upper mezzanine between corridor & portrait gallery.
    c.vaulted_chamber(co0 - 4, corr_top - 6, co1 + 4, f2_y + 4, 8, 14, SiteMat::CryptStone, SiteMat::WoodWall);
    c.rect_fg(650, corr_top - 8, 692, corr_top + 4, SiteMat::Air);
    c.platform(648, 694, corr_top - 2);
    c.spawn(580, y_g, Spawn::Creature("skeleton"));
    c.spawn(640, y_g, Spawn::Creature("rat_lithe"));
    c.spawn(500, corr_top + 4, Spawn::Creature("zombie"));
    c.spawn(460, corr_top + 4, Spawn::Chest);

    // 3C. Grand Dark Foyer (740..985, towering 164-tall vaulted entrance hall!)
    c.vaulted_chamber(fo0 - 4, y_g - 4, fo1 + 4, f2_y + 6, 9, 28, SiteMat::CryptStone, SiteMat::StoneWall);
    c.pointed_arch_cut(fo0, y_g, 16, 38, 56, SiteMat::StoneWall);
    c.pointed_arch_cut(fo1, y_g, 18, 46, 70, SiteMat::StoneWall);
    // Grand asymmetrical sweeping stone staircase up to the 2nd floor Portrait Gallery!
    c.stair_run(fo0 + 38, y_g + 4, fo1 - 44, f2_y - 2, SiteMat::CarvedStone);
    c.platform(fo0 + 18, fo1 - 18, f2_y - 4);
    // Single lone cracked moonlit rose window high in the dark foyer vault.
    c.rose_window((fo0 + fo1) / 2, y_g + 114, 19, SiteMat::CarvedStone, SiteMat::LeadedGlass);
    c.spawn((fo0 + fo1) / 2, y_g, Spawn::Prop("candle"));
    c.spawn(fo0 + 82, y_g, Spawn::Creature("armored_skeleton"));

    // 3D. COLOSSAL DARK BALLROOM / BANQUET HALL (985..1380, 395 × 168!)
    c.vaulted_chamber(ba0 - 4, y_g - 4, ba1 + 4, f2_y + 6, 9, 32, SiteMat::CryptStone, SiteMat::Plaster);
    // Re-open grand Foyer → Ballroom arch cleanly through both walls.
    c.pointed_arch_cut(ba0, y_g, 18, 46, 70, SiteMat::StoneWall);
    for px in [1065, 1180, 1295] {
        c.classical_column(px, y_g, 152, 6, None, true, seed ^ px as u64);
    }
    // Tall narrow moonlit lancets (dim leaded glass, NOT bright cozy daylight!).
    c.lancet_window(1122, y_g + 34, 7, 74, SiteMat::CarvedStone, SiteMat::LeadedGlass);
    c.lancet_window(1238, y_g + 34, 7, 74, SiteMat::CarvedStone, SiteMat::LeadedGlass);
    // Upper musicians' combat balconies & broken chandelier ledges!
    c.platform(ba0 + 32, ba0 + 145, y_g + 64);
    c.platform(ba1 - 145, ba1 - 32, y_g + 64);
    c.platform(1120, 1245, y_g + 106);
    c.pointed_arch_cut(ba1, y_g, 12, 38, 56, SiteMat::WoodWall);
    c.spawn(1090, y_g, Spawn::Creature("armored_skeleton"));
    c.spawn(1240, y_g, Spawn::Creature("skeleton_archer"));
    c.spawn(1180, y_g + 110, Spawn::Creature("chain_wraith"));
    c.spawn(1310, y_g + 68, Spawn::Creature("skeleton_mage"));

    // 3E. Servants' Wing & Kitchen (1380..1590) + Cellar Stair Descent!
    c.vaulted_chamber(sv0 - 4, y_g - 4, sv1 + 4, y_g + 112, 8, 14, SiteMat::CryptStone, SiteMat::WoodWall);
    c.pointed_arch_cut(sv0, y_g, 16, 38, 56, SiteMat::WoodWall);
    c.pointed_arch_cut(sv1, y_g, 16, 38, 56, SiteMat::StoneWall);
    // Stairway punching cleanly down from Servants' Hall into East Wine Cellars!
    c.rect_fg(1455, y_g - 12, 1528, y_g + 4, SiteMat::Air);
    c.stair_run(1460, y_g - 2, 1534, t1_y0 + 16, SiteMat::CryptStone);
    // Brick kitchen hearth chimney rising up through the east roofline.
    c.rect(1412, y_g, 1428, y_g + 220, SiteMat::Brick, SiteMat::Brick);
    c.rect(1414, y_g, 1426, y_g + 24, SiteMat::Air, SiteMat::Brick);
    c.spawn(1438, y_g, Spawn::Creature("zombie"));
    c.spawn(1545, y_g, Spawn::Creature("rat_lithe"));

    // 3F. Half-Collapsed East Conservatory / Ruined Chapel (1590..1808)
    //     Broken vaulted stone ribs open to the sky & overgrown with vines!
    c.vaulted_chamber(cn0 - 4, y_g - 4, cn1, y_g + 142, 8, 28, SiteMat::CarvedStone, SiteMat::StoneWall);
    c.pointed_arch_cut(cn0, y_g, 16, 38, 56, SiteMat::StoneWall);
    c.pointed_arch_cut(cn1 - 4, y_g, 16, 42, 62, SiteMat::Keep);
    // Tall broken gothic conservatory glass wall.
    c.lancet_window(1655, y_g + 22, 12, 74, SiteMat::CarvedStone, SiteMat::StainedGlass);
    c.lancet_window(1735, y_g + 22, 12, 74, SiteMat::CarvedStone, SiteMat::LeadedGlass);
    c.buttress(cn1, y_g, 118, 1, 16, SiteMat::CarvedStone);
    // Deliberately collapse the conservatory roof dramatically open to the sky!
    for lx in 1630i32..1776 {
        let d = ((lx - 1703).abs() as f32 / 74.0).min(1.0);
        let drop = (52.0 * (1.0 - d * d)) as i32;
        for ly in (y_g + 142 - drop)..(y_g + 150) {
            c.set(lx, ly, SiteMat::Air, SiteMat::Keep);
        }
    }
    c.spawn(1700, y_g, Spawn::Chest);
    c.spawn(1655, y_g, Spawn::Creature("zombie_warlock"));

    // =========================================================================
    // ABOVE GROUND — FLOOR 2: PORTRAIT GALLERY, TWO-STORY LIBRARY & ATTICS
    // =========================================================================
    let f3_y = f2_y + 114;

    // 4A. Upper Dark Portrait Gallery (420..985) — connects Spire → Foyer → Library!
    c.vaulted_chamber(co0 - 4, f2_y - 4, fo1 + 4, f3_y, 8, 18, SiteMat::CryptStone, SiteMat::Plaster);
    c.pointed_arch_cut(co0, f2_y, 16, 36, 54, SiteMat::StoneWall);
    c.pointed_arch_cut(fo1, f2_y, 16, 38, 56, SiteMat::WoodWall);
    // Open landing hole from Foyer grand staircase up into the Gallery.
    c.rect_fg(fo0 + 60, f2_y - 10, fo1 - 30, f2_y + 4, SiteMat::Air);
    c.platform(fo0 + 56, fo1 - 26, f2_y - 2);
    for nx in [470, 560, 650, 740, 860] {
        c.bg_niche(nx, f2_y + 12, 14, 52, SiteMat::Timber, SiteMat::WoodWall);
    }
    c.spawn(520, f2_y + 4, Spawn::Creature("skeleton_mage"));
    c.spawn(690, f2_y + 4, Spawn::Creature("zombie_crimson"));

    // 4B. Two-Story Ruined Library (985..1380, f2_y..f2_y+148!)
    let lib_top = f2_y + 148;
    c.vaulted_chamber(ba0 - 4, f2_y - 4, ba1 + 4, lib_top, 8, 22, SiteMat::CryptStone, SiteMat::WoodWall);
    c.pointed_arch_cut(ba0, f2_y, 16, 38, 56, SiteMat::WoodWall);
    // Tall dark background bookcases lining both tiers of the library!
    for bx in [1015, 1085, 1155, 1225, 1295] {
        c.bg_bookshelf(bx, f2_y + 4, bx + 46, f2_y + 62);
        c.bg_bookshelf(bx, f2_y + 72, bx + 46, lib_top - 16);
    }
    c.platform(ba0 + 24, ba1 - 24, f2_y + 66);
    // Secret study hidden behind a `FalseAshlar` wall on the east end of the Library!
    c.vaulted_chamber(sv0 - 4, y_g + 106, sv1 + 4, f3_y, 8, 16, SiteMat::CryptStone, SiteMat::WoodWall);
    c.rect_fg(ba1 - 6, f2_y + 4, ba1 + 8, f2_y + 56, SiteMat::FalseAshlar);
    c.spawn(sv0 + 70, y_g + 114, Spawn::Chest);
    c.spawn(sv0 + 110, y_g + 114, Spawn::Prop("candle"));
    c.marker(sv0 + 90, y_g + 118, SiteMarkerKind::Lore("mansion_secret_study"));

    c.spawn(1140, f2_y + 4, Spawn::Creature("necromancer"));
    c.spawn(1240, f2_y + 70, Spawn::Creature("skeleton_mage"));
    c.spawn(1040, f2_y + 70, Spawn::Chest);
    c.marker(1180, f2_y + 8, SiteMarkerKind::Lore("mansion_library"));

    // 4C. Steep Dark-Slate Gothic Roofs, Attics & Crooked Chimneys!
    //     Asymmetrical multi-gable skyline: west gallery gable + higher library gable + east mansard.
    c.rect(500, f3_y - 8, 516, f3_y + 105, SiteMat::Brick, SiteMat::Brick);
    c.rect(1285, lib_top - 8, 1303, lib_top + 115, SiteMat::Brick, SiteMat::Brick);

    // West Gallery dark-slate pitched roof + dusty bat-infested attic.
    c.pitched_roof(co0 - 6, fo1 + 6, f3_y - 6, 98, 14, SiteMat::Slate, SiteMat::WoodWall, SiteMat::Timber);
    for lx in (co0 + 36)..(fo1 - 36) {
        let ceil = Canvas::roof_underside(co0 - 6, fo1 + 6, f3_y - 6, 98, 14, lx);
        for ly in f3_y..ceil {
            c.set(lx, ly, SiteMat::Air, SiteMat::WoodWall);
        }
    }
    // Hatch from Portrait Gallery up into the dark attic!
    c.rect_fg(610, f3_y - 10, 646, f3_y + 4, SiteMat::Air);
    c.platform(606, 650, f3_y - 2);
    c.spawn(690, f3_y + 16, Spawn::Creature("vampire_bat"));
    c.spawn(760, f3_y + 16, Spawn::Creature("vampire_bat"));
    c.spawn(830, f3_y + 4, Spawn::Chest);

    // Tall Library dark-slate pitched roof rising asymmetrically higher!
    c.pitched_roof(ba0 - 8, ba1 + 8, lib_top - 6, 108, 14, SiteMat::Slate, SiteMat::WoodWall, SiteMat::Timber);
    for lx in (ba0 + 44)..(ba1 - 44) {
        let ceil = Canvas::roof_underside(ba0 - 8, ba1 + 8, lib_top - 6, 108, 14, lx);
        for ly in lib_top..ceil {
            c.set(lx, ly, SiteMat::Air, SiteMat::WoodWall);
        }
    }
    c.rect_fg(1165, lib_top - 10, 1200, lib_top + 4, SiteMat::Air);
    c.platform(1160, 1204, lib_top - 2);
    c.spawn(1120, lib_top + 14, Spawn::Creature("vampire_bat"));
    c.spawn(1240, lib_top + 4, Spawn::Chest);

    // Servants' wing dark-slate pitched roof.
    c.pitched_roof(sv0 - 4, sv1 + 6, f3_y - 6, 68, 10, SiteMat::Slate, SiteMat::WoodWall, SiteMat::Timber);

    // Heavy organic weathering: ragged eroded stone, moss, vines, cobwebs, roof breaches!
    c.weather(seed, Weather { collapse: 0.22, collapse_y0: f3_y + 16, wear: 0.36, erode: 0.40, moss: 0.36, vines: 0.055, glow_vines: false, webs: 0.36, charred: false });
    c.finish(SiteKind::HauntedMansion, (cx, ground), 0.16, 0.30)
}

// ---------------------------------------------------------------------------
// 4. Ancient Númenórean / Classical Colonnade Ruin (Overworld — LOTR / Greek)
//    Weathered pale stepped terrace half-buried in grass, towering fluted
//    columns (half holding a fractured pediment/architrave, others snapped
//    with fallen tilted column drums resting in moss & wildflowers!), plus a
//    hidden cracked-stone reliquary crypt below.
// ---------------------------------------------------------------------------

fn build_ancient_colonnade(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 330;
    let h = 205;
    let ground = surface(cx);
    let y_floor = 54;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    // Broad stepped classical stylobate terrace sunk organically into the hill.
    c.foundation(24, w - 24, y_floor, SiteMat::CarvedStone, surface);
    c.rect(28, y_floor - 4, w - 28, y_floor + 4, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.rect(42, y_floor + 4, w - 42, y_floor + 10, SiteMat::CarvedStone, SiteMat::CarvedStone);
    let deck = y_floor + 10;

    // Hidden ancient stone burial niche under the center terrace (cracked slab).
    c.vaulted_chamber(w / 2 - 44, 12, w / 2 + 44, y_floor + 2, 7, 10, SiteMat::CarvedStone, SiteMat::StoneWall);
    c.rect_fg(w / 2 - 12, y_floor - 4, w / 2 + 12, deck, SiteMat::CrackedStone);
    c.spawn(w / 2, 20, Spawn::Chest);
    c.spawn(w / 2 - 22, 20, Spawn::Creature("skeleton"));

    // Six grand fluted classical columns!
    // Left half stands intact supporting a broken carved architrave + half-pediment;
    // right half has dramatically snapped columns with fallen tilted drums!
    let col_h = 92;
    let xs = [66, 108, 150, 192, 234, 274];
    let intact_n = 3 + (seed % 2) as usize; // 3 or 4 intact columns on one side
    let flip = (seed >> 3) & 1 == 1;
    let arch_y = deck + col_h;

    for (i, &col_x) in xs.iter().enumerate() {
        let ord = if flip { xs.len() - 1 - i } else { i };
        if ord < intact_n {
            c.classical_column(col_x, deck, col_h, 7, None, true, seed ^ i as u64);
        } else {
            let bh = match ord - intact_n {
                0 => 56 + (seed as i32 % 14),
                1 => 32 + (seed as i32 % 12),
                _ => 22,
            };
            c.classical_column(col_x, deck, col_h, 7, Some(bh), false, seed ^ (i as u64 + 7));
            // Fallen broken column drum resting tilted in the moss & rubble beside it!
            let dir = if flip { -1 } else { 1 };
            let drum_x = (col_x + dir * 20).clamp(24, w - 24);
            let tilt = if (i & 1) == 0 { 0.24 } else { -0.32 };
            c.fallen_drum(drum_x, deck + 6, 15, 6, tilt);
        }
    }

    // Broken carved entablature & half-collapsed triangular classical pediment
    // resting solidly on the background columns (rendered in bg/fg cleanly so
    // nothing floats disconnected in mid-air when physics wakes!).
    let (e0, e1) = if flip {
        (xs[xs.len() - intact_n] - 16, xs[xs.len() - 1] + 18)
    } else {
        (xs[0] - 18, xs[intact_n - 1] + 16)
    };
    // Make the outer corner column foreground solid so the pediment is physically
    // grounded to the terrace!
    let anchor_col = if flip { xs[xs.len() - 1] } else { xs[0] };
    c.classical_column(anchor_col, deck, col_h, 7, None, false, seed ^ 99);
    c.rect(e0, arch_y, e1, arch_y + 14, SiteMat::CarvedStone, SiteMat::CarvedStone);
    let ped_cx = w / 2;
    let ped_half = (xs[5] - xs[0]) / 2 + 18;
    for lx in e0..=e1 {
        let d = (lx - ped_cx).abs();
        let ph = (28 * (ped_half - d).max(0)) / ped_half.max(1);
        for dy in 0..ph {
            let mat = if dy >= ph - 4 { SiteMat::CarvedStone } else { SiteMat::Stone };
            c.set(lx, arch_y + 14 + dy, mat, mat);
        }
    }

    // Distant fallen rubble & broken sentinel plinth at the center of the ruin.
    c.broken_statue(w / 2, deck, 56, seed ^ 0x44);
    c.spawn(xs[1], deck, Spawn::Prop("candle"));
    c.marker(w / 2, deck + 6, SiteMarkerKind::Lore("ancient_colonnade"));
    c.marker(w / 2, deck + 4, SiteMarkerKind::Shrine);

    c.weather(seed, Weather { collapse: 0.14, collapse_y0: arch_y + 8, wear: 0.34, erode: 0.44, moss: 0.50, vines: 0.09, glow_vines: false, webs: 0.08, charred: false });
    c.finish(SiteKind::AncientColonnade, (cx, ground), 0.20, 0.28)
}

// ---------------------------------------------------------------------------
// 5. Fallen Monolith & Classical Arch (Small LOTR Crossroads Ruin)
// ---------------------------------------------------------------------------

fn build_fallen_monolith(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 168;
    let h = 156;
    let ground = surface(cx);
    let y_floor = 40;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    let scx = w / 2;
    c.foundation(22, w - 22, y_floor, SiteMat::CarvedStone, surface);
    c.rect(24, y_floor - 3, w - 24, y_floor + 4, SiteMat::CarvedStone, SiteMat::CarvedStone);
    let deck = y_floor + 4;

    // Monumental ancient semicircular stone archway (weathered, open to sky, one
    // side partially collapsed) + broken Númenórean sentinel beside it!
    let arch_cx = scx - 16;
    c.rect(arch_cx - 32, deck, arch_cx + 32, deck + 72, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.round_arch_cut(arch_cx, deck, 20, 42, SiteMat::Keep);
    // Sculpt ancient weathered gable crown above the arch.
    for dx in -34i32..=34 {
        let ph = (16 * (34 - dx.abs())) / 34;
        for dy in 0..ph {
            c.set(arch_cx + dx, deck + 72 + dy, SiteMat::CarvedStone, SiteMat::CarvedStone);
        }
    }
    // Weathered broken hooded sentinel statue & fallen column drum on the right!
    c.broken_statue(scx + 36, deck, 64, seed ^ 0x55);
    c.fallen_drum(scx + 12, deck + 5, 13, 5, 0.28);

    // Hidden cracked-stone offering niche below the arch.
    c.rect(arch_cx - 14, y_floor - 20, arch_cx + 14, y_floor - 4, SiteMat::Air, SiteMat::StoneWall);
    c.rect(arch_cx - 18, y_floor - 24, arch_cx + 18, y_floor - 20, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.rect_fg(arch_cx - 10, y_floor - 4, arch_cx + 10, deck, SiteMat::CrackedStone);
    if hash(&[seed, 0x54, cx as u64]).is_multiple_of(2) {
        c.spawn(arch_cx, y_floor - 19, Spawn::Chest);
    }

    c.spawn(arch_cx, deck, Spawn::Prop("candle"));
    c.marker(arch_cx, deck + 8, SiteMarkerKind::Shrine);
    c.marker(scx + 36, deck + 8, SiteMarkerKind::Lore("fallen_monolith"));

    c.weather(seed, Weather { collapse: 0.34, collapse_y0: deck + 58, wear: 0.36, erode: 0.50, moss: 0.52, vines: 0.11, glow_vines: false, webs: 0.06, charred: false });
    c.finish(SiteKind::FallenMonolith, (cx, ground), 0.22, 0.28)
}

// ---------------------------------------------------------------------------
// 6. Ancient Watch-Keep (Weathertop / Amon Sûl Battered Ring-Keep)
// ---------------------------------------------------------------------------

fn build_watchtower(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 200;
    let h = 285;
    let ground = surface(cx);
    let y_floor = 58;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    let tcx = w / 2;
    let top_y = y_floor + 190;
    c.foundation(tcx - 62, tcx + 62, y_floor, SiteMat::CarvedStone, surface);

    // Underground cellar vault beneath the watch-keep.
    c.vaulted_chamber(tcx - 46, 12, tcx + 46, y_floor + 2, 8, 12, SiteMat::CryptStone, SiteMat::StoneWall);
    c.rect_fg(tcx - 10, y_floor - 6, tcx + 10, y_floor + 2, SiteMat::CrackedStone);
    c.spawn(tcx, 20, Spawn::Chest);
    c.spawn(tcx - 20, 20, Spawn::Creature("skeleton"));

    // Battered tapered ancient stone ring-keep (wider at base, narrowing as it climbs!).
    for ly in y_floor..top_y {
        let t = (ly - y_floor) as f32 / (top_y - y_floor) as f32;
        let outer_hw = (54.0 - t * 12.0).round() as i32;
        let inner_hw = outer_hw - 10;
        for dx in -outer_hw..=outer_hw {
            let m = if dx.abs() < inner_hw { SiteMat::Air } else { SiteMat::CarvedStone };
            c.set(tcx + dx, ly, m, SiteMat::StoneWall);
        }
    }
    // Weathered asymmetrical broken upper ring crown (one side sheared much lower!).
    for dx in -44i32..=44 {
        let diag = (dx + 22) / 3;
        let rim = top_y + 10 - diag.max(0);
        for ly in rim..(top_y + 20) {
            c.set(tcx + dx, ly, SiteMat::Air, SiteMat::Keep);
        }
    }
    // Grounded arched openings punched cleanly through the lower ring-keep wall
    // (leaving sturdy stone buttress piers grounded on the exterior!).
    c.buttress(tcx - 54, y_floor, 90, -1, 14, SiteMat::CarvedStone);
    c.buttress(tcx + 54, y_floor, 90, 1, 14, SiteMat::CarvedStone);
    c.round_arch_cut(tcx - 49, y_floor, 10, 36, SiteMat::Keep);
    c.round_arch_cut(tcx + 49, y_floor, 10, 36, SiteMat::Keep);
    // Re-ground outer pier footing beneath both buttresses so outer walls sit firmly.
    c.rect(tcx - 68, y_floor - 4, tcx - 58, y_floor + 54, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.rect(tcx + 58, y_floor - 4, tcx + 68, y_floor + 54, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.fallen_drum(tcx + 80, y_floor + 5, 14, 6, -0.30);

    c.platform(tcx - 38, tcx + 12, y_floor + 48);
    c.platform(tcx - 12, tcx + 36, y_floor + 98);
    c.platform(tcx - 34, tcx + 16, y_floor + 146);
    c.lancet_window(tcx, y_floor + 64, 5, 30, SiteMat::CarvedStone, SiteMat::LeadedGlass);
    c.lancet_window(tcx, y_floor + 122, 5, 30, SiteMat::CarvedStone, SiteMat::LeadedGlass);

    c.spawn(tcx + 12, y_floor, Spawn::Prop("candle"));
    c.spawn(tcx - 14, y_floor + 102, Spawn::Creature("skeleton_archer"));
    c.spawn(tcx - 8, y_floor + 150, Spawn::Chest);
    c.marker(tcx, y_floor + 4, SiteMarkerKind::Lore("ancient_watchkeep"));

    c.weather(seed, Weather { collapse: 0.36, collapse_y0: top_y - 34, wear: 0.40, erode: 0.48, moss: 0.44, vines: 0.08, glow_vines: false, webs: 0.25, charred: false });
    c.finish(SiteKind::Watchtower, (cx, ground), 0.22, 0.28)
}

// ---------------------------------------------------------------------------
// 7. Ancient Stone Viaduct / Broken Bridge (Númenórean Semicircular Arches)
// ---------------------------------------------------------------------------

fn build_broken_bridge(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 264;
    let h = 156;
    let left_y = surface(cx - 110);
    let right_y = surface(cx + 110);
    let deck_world = left_y.max(right_y) + 20;
    let deck_ly = 100;
    let x0 = cx - w / 2;
    let y0 = deck_world - deck_ly;
    let mut c = Canvas::new(x0, y0, w, h);

    for px in [16, 118, 222] {
        c.foundation(px, px + 26, deck_ly, SiteMat::CarvedStone, surface);
    }
    c.rect(8, deck_ly - 14, w - 8, deck_ly, SiteMat::CarvedStone, SiteMat::CarvedStone);
    c.rect(12, deck_ly, w - 12, deck_ly + 8, SiteMat::Stone, SiteMat::Keep);

    // Semicircular classical stone spans carved cleanly ABOVE natural ground!
    for acx in [80i32, 184] {
        for dx in -38i32..=38 {
            let lx = acx + dx;
            let ground_ly = (surface(x0 + lx) - y0).max(8);
            if let Some(top) = Canvas::round_arch_y(dx, 38, 48) {
                for ly in ground_ly..top.min(deck_ly - 10) {
                    c.set(lx, ly, SiteMat::Air, SiteMat::Keep);
                }
            }
        }
    }
    // Collapsed central span + fallen rubble directly atop the cracked central pier.
    for lx in 114i32..150 {
        let d = (lx - 132).abs();
        let cut = 20 - d / 2;
        for ly in (deck_ly - cut).max(deck_ly - 20)..=(deck_ly + 10) {
            c.set(lx, ly, SiteMat::Air, SiteMat::Keep);
        }
    }
    for lx in 120i32..144 {
        let d = (lx - 132).abs() as f32 / 13.0;
        let mh = (7.0f32 * (1.0 - d * d)).max(0.0) as i32;
        if let Some(pier_y) = (10..deck_ly).rev().find(|&y| c.get_fg(lx, y).is_solid()) {
            for dy in 1..=mh {
                c.set_fg(lx, pier_y + dy, SiteMat::Gravel);
            }
        }
    }
    c.spawn(80, (surface(x0 + 80) - y0).clamp(8, deck_ly - 20), Spawn::Chest);
    c.spawn(184, (surface(x0 + 184) - y0).clamp(8, deck_ly - 20), Spawn::Creature("skeleton"));

    c.weather(seed, Weather { collapse: 0.22, collapse_y0: deck_ly - 4, wear: 0.38, erode: 0.48, moss: 0.50, vines: 0.10, glow_vines: false, webs: 0.10, charred: false });
    c.finish(SiteKind::BrokenBridge, (cx, deck_world), 0.20, 0.26)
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

/// Plan all dark-fantasy Sites & ancient Númenórean ruins deterministically.
pub fn plan(ctx: &PlanCtx<'_>) -> Sites {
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
    let clear = |cx: i32, half: i32, list: &[Site]| {
        cx - half > ctx.ocean_w + 300
            && cx + half < ctx.width - ctx.ocean_w - 300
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

    // 2. The Undertower (looming Sealed Spire Base at the Dark-Wood rim of the start valley).
    let tower_candidates = [ctx.start.0 - 220, ctx.start.1 + 220, ctx.mid - 1450, ctx.mid + 1450];
    let mut tower_x = None;
    for base_x in tower_candidates {
        for off in [0, -180, 180, -360, 360, -540, 540] {
            let x = base_x + off;
            if dry(x - 220, x + 220) && flat_enough(x, 190, 52) && clear(x, 220, &out) {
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

    // 3. Sprawling Haunted Manors (~1,840×840 mega-dungeons perched across rolling
    //    Forest / DeepForest / Swamp / Plains estates!).
    let mansion_target = (ctx.scale.count * 1.4).round().clamp(1.0, 3.0) as usize;
    let mut mansions = 0;
    let margin_m = 980;
    if ctx.width - 2 * (ctx.ocean_w + margin_m) > 400 {
        for _ in 0..mansion_target * 260 {
            if mansions >= mansion_target {
                break;
            }
            let x = pick_i32(&mut rng, ctx.ocean_w + margin_m, ctx.width - ctx.ocean_w - margin_m);
            if (x - ctx.mid).abs() < 1500 {
                continue;
            }
            let b = ctx.biomes[x as usize];
            if !matches!(b, Biome::Forest | Biome::DeepForest | Biome::Swamp | Biome::Plains) {
                continue;
            }
            // Terraced foundations tolerate rolling hills cleanly (up to 135 cells relief!).
            if dry(x - 930, x + 930) && flat_enough(x, 880, 135) && clear(x, 940, &out) {
                out.push(build_haunted_mansion(ctx.seed ^ hash(&[0x303, mansions as u64]), x, &at));
                mansions += 1;
            }
        }
        // Fallback pass on small worlds: allow any non-ocean, non-mountain land
        // (even spanning a gentle swamp/forest border) so a small world still gets
        // its flagship Haunted Manor!
        if mansions == 0 {
            for x in (ctx.ocean_w + margin_m..ctx.width - ctx.ocean_w - margin_m).step_by(80) {
                if (x - ctx.mid).abs() < 1200 {
                    continue;
                }
                let b = ctx.biomes[x as usize];
                if matches!(b, Biome::Ocean | Biome::Mountains) {
                    continue;
                }
                if flat_enough(x, 880, 180) && clear(x, 920, &out) {
                    out.push(build_haunted_mansion(ctx.seed ^ 0x303, x, &at));
                    break;
                }
            }
        }
    }

    // 4. Ancient Overworld Ruins (Númenórean Colonnades, Fallen Monoliths,
    //    Weathertop Watch-Keeps, Ancient Viaduct Bridges) strewn across the wilds!
    let ruin_target = (ctx.scale.count * 16.0).round().clamp(8.0, 56.0) as usize;
    let mut ruins = 0;
    for _ in 0..ruin_target * 55 {
        if ruins >= ruin_target {
            break;
        }
        let x = pick_i32(&mut rng, ctx.ocean_w + 450, ctx.width - ctx.ocean_w - 450);
        if (x - ctx.mid).abs() < 560 {
            continue;
        }
        let b = ctx.biomes[x as usize];
        if b == Biome::Ocean {
            continue;
        }
        let pick = ruins % 4;
        let s = hash(&[ctx.seed, 0x404, ruins as u64]);
        match pick {
            0 if !matches!(b, Biome::Mountains | Biome::Tundra) && dry(x - 175, x + 175) && flat_enough(x, 155, 42) && clear(x, 180, &out) => {
                out.push(build_ancient_colonnade(s, x, &at));
                ruins += 1;
            }
            1 if dry(x - 95, x + 95) && flat_enough(x, 82, 32) && clear(x, 100, &out) => {
                out.push(build_fallen_monolith(s, x, &at));
                ruins += 1;
            }
            2 if dry(x - 110, x + 110) && flat_enough(x, 95, 40) && clear(x, 120, &out) => {
                out.push(build_watchtower(s, x, &at));
                ruins += 1;
            }
            3 if !matches!(b, Biome::Mountains | Biome::Tundra) && dry(x - 140, x + 140) && flat_enough(x, 125, 52) && clear(x, 145, &out) => {
                out.push(build_broken_bridge(s, x, &at));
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
