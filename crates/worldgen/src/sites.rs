//! Cell-accurate dark-fantasy Sites: from small mossy roadside ruins to
//! monumental towers, sprawling haunted mansions, and vaulted underground
//! sanctums.
//!
//! Each `Site` is compiled once during `WorldPlan` construction into a compact
//! 2-byte-per-cell (`fg`, `bg`) canvas using gothic architectural primitives
//! (pointed arches, vaulted ceilings, lancet & rose stained-glass windows,
//! pitched roofs, buttresses, walkable stairs, terrain-hugging foundations)
//! followed by an organic ruin & weathering pass (ragged collapses with fallen
//! rubble cones, moss, hanging vines, cobwebs, and earth blending).
//!
//! Combat spaces are generously proportioned for `canon42` movement (player
//! ~42 cells tall, bosses up to 68 cells): doorways are 48–60 cells tall,
//! combat halls 115–165 cells tall and 180–320 cells wide.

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
            Self::Ashlar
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteKind {
    Sanctuary,
    Undertower,
    HauntedMansion,
    Wayshrine,
    Watchtower,
    RuinedHovel,
    BrokenBridge,
    SunkenVault,
}

impl SiteKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Sanctuary => "sanctuary",
            Self::Undertower => "undertower",
            Self::HauntedMansion => "haunted_mansion",
            Self::Wayshrine => "wayshrine",
            Self::Watchtower => "watchtower",
            Self::RuinedHovel => "ruined_hovel",
            Self::BrokenBridge => "broken_bridge",
            Self::SunkenVault => "sunken_vault",
        }
    }

    /// Major landmark shown on world maps / `worldview`.
    pub fn is_landmark(self) -> bool {
        matches!(self, Self::Sanctuary | Self::Undertower | Self::HauntedMansion | Self::SunkenVault | Self::Watchtower)
    }
}

/// Interactive / narrative hooks placed directly in site blueprints so future
/// scroll, dialogue, shrine, and puzzle systems can bind to exact spots.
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
    /// Anchor (typically center-x, ground-y) for landmarks and distance checks.
    pub anchor: (i32, i32),
    /// Row-major (`ly * w + lx`), `y` increasing upward.
    fg: Vec<SiteMat>,
    bg: Vec<SiteMat>,
    pub spawns: Vec<(i32, i32, Spawn)>,
    pub markers: Vec<(i32, i32, SiteMarkerKind)>,
    /// Subtle per-site masonry wear applied during chunk shading.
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

    /// True if any site's horizontal footprint (expanded by `margin`) covers `x`.
    pub fn near_column(&self, x: i32, margin: i32) -> bool {
        self.list.iter().any(|s| x >= s.x0 - margin && x < s.x0 + s.w + margin)
    }

    /// True if a surface site covers `x` within `margin` (used to keep trees
    /// from sprouting straight through interiors).
    pub fn surface_blocks(&self, x: i32, margin: i32) -> bool {
        self.list.iter().filter(|s| s.kind != SiteKind::SunkenVault).any(|s| x >= s.x0 - margin && x < s.x0 + s.w + margin)
    }

    pub fn sanctuary_bounds(&self) -> Option<(i32, i32, i32, i32)> {
        self.list.iter().find(|s| s.kind == SiteKind::Sanctuary).map(Site::bbox)
    }

    pub fn checksum(&self) -> u64 {
        let mut h = 0x517E_0001u64;
        for s in &self.list {
            h = hash(&[h, s.checksum()]);
        }
        h
    }
}

// ---------------------------------------------------------------------------
// Architectural Drawing Canvas & Organic Weathering Engine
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

    /// Stepped, terrain-hugging stone foundation under `x0..x1` from `y_floor`
    /// down into natural ground, plus subtle earthen banking at both sides so
    /// structures feel seated in centuries of earth.
    fn foundation(&mut self, x0: i32, x1: i32, y_floor: i32, stone: SiteMat, surface: &dyn Fn(i32) -> i32) {
        for lx in x0..x1 {
            let wx = self.x0 + lx;
            let ground_ly = (surface(wx) - self.y0).clamp(2, y_floor);
            // Taper outward slightly at the skirt for a grounded masonry footing.
            let sink = (ground_ly - 14).max(0);
            for ly in sink..y_floor {
                let m = if ly < ground_ly - 6 && ((lx * 3 + ly * 7) & 7) == 0 { SiteMat::Cobblestone } else { stone };
                self.set(lx, ly, m, stone);
            }
        }
        // Subtle sloped dirt/grass embankment lapping up the outer plinth edges.
        for side in [-1i32, 1] {
            let edge = if side < 0 { x0 } else { x1 - 1 };
            for step in 1..=22 {
                let lx = edge + side * step;
                let wx = self.x0 + lx;
                let ground_ly = surface(wx) - self.y0;
                let bank = y_floor - (step * 2 / 3);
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
        // Ogive / lancet curve: steep near the walls, crisp pointed apex.
        let curve = (1.0 - t).powf(0.68);
        Some(spring_h + (span * curve).round() as i32)
    }

    /// Carve a pointed gothic opening in the foreground (walls/doorways/arches)
    /// while setting its background to `bg_fill`.
    fn pointed_arch_cut(&mut self, cx: i32, y_base: i32, half_w: i32, spring_h: i32, apex_h: i32, bg_fill: SiteMat) {
        for dx in -half_w..=half_w {
            if let Some(top) = Self::arch_y(dx, half_w, spring_h, apex_h) {
                for dy in 0..top {
                    self.set(cx + dx, y_base + dy, SiteMat::Air, bg_fill);
                }
            }
        }
    }

    /// Draw a pointed gothic stone arch frame around an opening.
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

    /// Tall pointed gothic lancet window set into the background wall (real
    /// `window: true` glass so colored light streams through!).
    fn lancet_window(&mut self, cx: i32, y_base: i32, half_w: i32, h: i32, frame: SiteMat, glass: SiteMat) {
        let spring = (h * 65) / 100;
        let ohw = half_w + 3;
        for dx in -ohw..=ohw {
            if let Some(outer_top) = Self::arch_y(dx, ohw, spring, h + 3) {
                let inner_top = Self::arch_y(dx, half_w, spring, h).unwrap_or(0);
                for dy in -2..outer_top {
                    let is_inner = dx.abs() <= half_w && dy >= 0 && dy < inner_top;
                    if is_inner {
                        // Delicate central stone mullion + horizontal transom bar.
                        let mullion = half_w >= 6 && dx.abs() <= 1 && dy < inner_top - 4;
                        let transom = h >= 36 && (dy - spring / 2).abs() <= 1;
                        self.set_bg(cx + dx, y_base + dy, if mullion || transom { frame } else { glass });
                    } else if dy >= -2 {
                        self.set_bg(cx + dx, y_base + dy, frame);
                    }
                }
            }
        }
    }

    /// Circular gothic rose window with radial stone tracery spokes in the
    /// background layer (casts colored light shafts through `rose_glass`!).
    fn rose_window(&mut self, cx: i32, cy: i32, r: i32, frame: SiteMat, glass: SiteMat) {
        let outer = r + 3;
        for dy in -outer..=outer {
            for dx in -outer..=outer {
                let d2 = dx * dx + dy * dy;
                if d2 > outer * outer {
                    continue;
                }
                if d2 >= (r - 1) * (r - 1) || d2 <= 16 {
                    // Outer molded ring & central stone boss.
                    self.set_bg(cx + dx, cy + dy, frame);
                } else {
                    // 8-spoke wheel tracery.
                    let spoke = dx.abs() <= 1 || dy.abs() <= 1 || (dx.abs() - dy.abs()).abs() <= 1;
                    let inner_ring = (d2 - (r * r / 3)).abs() < r * 2;
                    self.set_bg(cx + dx, cy + dy, if spoke || inner_ring { frame } else { glass });
                }
            }
        }
    }

    /// Steep dark-fantasy pitched gable roof with overhanging eaves, roof
    /// tiles, and interior gable masonry/wood behind.
    fn pitched_roof(&mut self, x0: i32, x1: i32, y_eave: i32, peak_h: i32, overhang: i32, roof: SiteMat, gable_bg: SiteMat, beam: SiteMat) {
        let cx = (x0 + x1) / 2;
        let half = ((x1 - x0) / 2).max(1);
        let thick = 7;
        for lx in (x0 - overhang)..=(x1 + overhang) {
            let d = (lx - cx).abs();
            let top = y_eave + peak_h - (d * peak_h) / (half + overhang).max(1);
            let bot = (top - thick).max(y_eave - 3);
            // Gable background fill inside the outer walls under the roof pitch.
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
        // Decorative ridge cap / finial at apex.
        for dy in 1..=8 {
            let w = if dy < 4 { 2 } else { 1 };
            for dx in -w..=w {
                self.set(cx + dx, y_eave + peak_h + dy, roof, roof);
            }
        }
    }

    /// Underside Y of a `pitched_roof` at column `lx` (for carving habitable
    /// attic interiors cleanly underneath the diagonal roof slope).
    fn roof_underside(x0: i32, x1: i32, y_eave: i32, peak_h: i32, overhang: i32, lx: i32) -> i32 {
        let cx = (x0 + x1) / 2;
        let half = ((x1 - x0) / 2).max(1);
        let d = (lx - cx).abs();
        let top = y_eave + peak_h - (d * peak_h) / (half + overhang).max(1);
        top - 8
    }

    /// Stepped gothic exterior buttress leaning against a wall (`dir = -1` left, `+1` right).
    fn buttress(&mut self, x_wall: i32, y_base: i32, h: i32, dir: i32, w: i32, mat: SiteMat) {
        for dy in 0..h {
            // Three clean architectural set-backs as it climbs.
            let tier = (dy * 3) / h.max(1);
            let cur_w = (w - tier * (w / 3).max(2)).max(4);
            for s in 0..cur_w {
                let lx = x_wall + dir * s;
                self.set(lx, y_base + dy, mat, mat);
            }
        }
    }

    /// Castle / tower crenellations across `x0..x1` at height `y`.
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

    /// Background stone column with plinth and capital — gives visual depth in
    /// combat halls without obstructing movement or swings.
    fn bg_pillar(&mut self, cx: i32, y0: i32, y1: i32, half_w: i32, shaft: SiteMat, cap: SiteMat) {
        for ly in y0..y1 {
            let extra = if ly < y0 + 6 || ly >= y1 - 6 { 3 } else if ly < y0 + 10 || ly >= y1 - 10 { 1 } else { 0 };
            let m = if extra > 0 { cap } else { shaft };
            for dx in -(half_w + extra)..=(half_w + extra) {
                self.set_bg(cx + dx, ly, m);
            }
        }
    }

    /// One-way wooden combat/traversal platform (`Platform`, 4 cells thick).
    fn platform(&mut self, x0: i32, x1: i32, y: i32) {
        for lx in x0..x1 {
            for dy in 0..4 {
                self.set_fg(lx, y + dy, SiteMat::Platform);
            }
        }
    }

    /// Smoothly walkable stepped staircase from `(x0, y0)` up to `(x1, y1)`.
    /// Uses 4-cell risers on 8-cell treads so characters walk smoothly up
    /// without needing to jump.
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

    /// Hollow gothic vaulted hall: solid outer shell, open interior, gothic
    /// spandrel corbels in the top corners so ceilings feel arched and grand.
    fn vaulted_chamber(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, wall_t: i32, arch_drop: i32, wall: SiteMat, bg: SiteMat) {
        self.rect(x0, y0, x1, y1, wall, wall);
        let ix0 = x0 + wall_t;
        let ix1 = x1 - wall_t;
        let iy0 = y0 + wall_t;
        let iy1 = y1 - wall_t;
        self.rect(ix0, iy0, ix1, iy1, SiteMat::Air, bg);
        // Sculpt arched ceiling corbels at both upper corners.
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

    /// Organic dark-fantasy ruin & weathering pass:
    /// - Ragged roof/crown collapses that drop real cellular `Gravel` rubble cones
    ///   onto the solid floor below each breach.
    /// - Subtle cracked-stone / cobblestone masonry patches.
    /// - Moss blankets on upper sunlit horizontal surfaces, hanging moss/glow-vine
    ///   tendrils under arches, cobwebs in dark corners, and grass on floor rubble.
    fn weather(&mut self, seed: u64, cfg: Weather) {
        let mut rng = Rng::seeded(&[seed, 0xA9E_517E]);
        let unit = |r: &mut Rng| r.next_u32() as f32 / u32::MAX as f32;
        let pick_i32 = |r: &mut Rng, lo: i32, hi: i32| lo + (r.next_u32() % (hi - lo).max(1) as u32) as i32;

        // 1. Roof / top collapse breaches (only in `[collapse_y0..h]`).
        if cfg.collapse > 0.0 {
            let mut breaches: Vec<(i32, i32, i32)> = Vec::new();
            let mut lx = 6;
            while lx < self.w - 6 {
                if unit(&mut rng) < cfg.collapse {
                    let bw = pick_i32(&mut rng, 10, 28);
                    let bd = pick_i32(&mut rng, 14, 34);
                    breaches.push((lx, (lx + bw).min(self.w - 4), bd));
                    lx += bw + pick_i32(&mut rng, 18, 42);
                } else {
                    lx += 8;
                }
            }
            for (bx0, bx1, depth) in breaches {
                let cx = (bx0 + bx1) / 2;
                let half = ((bx1 - bx0) / 2).max(1);
                let mut dropped = 0i32;
                for x in bx0..bx1 {
                    // Find highest solid cell in this column above `collapse_y0`.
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
                // Pile fallen cellular rubble on the first solid floor beneath the breach.
                if dropped > 12 {
                    let mound_h = (dropped / (bx1 - bx0).max(1) / 2).clamp(3, 14);
                    for x in (bx0 - 6).max(2)..(bx1 + 6).min(self.w - 2) {
                        let d = ((x - cx).abs() as f32 / (half + 6).max(1) as f32).min(1.0);
                        let h_here = ((mound_h as f32) * (1.0 - d * d)).round() as i32;
                        if h_here <= 0 {
                            continue;
                        }
                        // Drop down from below `collapse_y0` to find a solid floor.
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

        // 2. Subtle masonry variation (cobblestone / cracked patches so large
        //    walls don't read as flat repetitive tiles).
        if cfg.wear > 0.0 {
            for ly in 2..self.h - 2 {
                for lx in 2..self.w - 2 {
                    let fg = self.get_fg(lx, ly);
                    if !matches!(fg, SiteMat::Ashlar | SiteMat::CryptStone | SiteMat::Brick) {
                        continue;
                    }
                    let patch = (hash(&[seed, 0xC1, (lx / 6) as u64, (ly / 6) as u64]) % 1000) as f32 / 1000.0;
                    if patch < cfg.wear * 0.22 {
                        self.set_fg(lx, ly, SiteMat::Cobblestone);
                    }
                }
            }
        }

        // 3. Overgrowth: moss blankets on exposed upper surfaces, hanging
        //    moss/glow-vines under ceilings & arches, cobwebs in upper corners,
        //    and wild grass tufts on open rubble.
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

                    // Floor & roof moss cushions.
                    if below.is_solid() && !matches!(below, SiteMat::Dirt | SiteMat::Grass) && r < cfg.moss {
                        let thick = if (h >> 12) % 3 == 0 { 2 } else { 1 };
                        for dy in 0..thick {
                            if matches!(self.get_fg(lx, ly + dy), SiteMat::Air | SiteMat::Keep) {
                                self.set_fg(lx, ly + dy, SiteMat::Moss);
                            }
                        }
                        // Occasional grass blade on sunlit gravel/moss.
                        if matches!(below, SiteMat::Gravel) && self.get_bg(lx, ly) == SiteMat::Keep && (h >> 18) % 5 == 0 {
                            for dy in 1..=4 {
                                if matches!(self.get_fg(lx, ly + dy), SiteMat::Air | SiteMat::Keep) {
                                    self.set_fg(lx, ly + dy, SiteMat::TallGrass);
                                }
                            }
                        }
                    }

                    // Hanging vines beneath arches, eaves, and vault ceilings.
                    if above.is_solid() && self.get_fg(lx, ly - 1) == SiteMat::Air {
                        let vh = hash(&[seed, 0xD2, lx as u64, ly as u64]);
                        if (vh % 1000) as f32 / 1000.0 < cfg.vines {
                            let len = 5 + (vh % 16) as i32;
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

        // 4. Cobweb hammocks tucked strictly into true shadowed room upper
        //    corners (requires a real thick wall >= 6 cells vertically and a
        //    real solid ceiling >= 6 cells horizontally, so webs never cling
        //    to stair steps or thin rafters).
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
                        // Verify real wall & ceiling runs (not thin stair treads).
                        let real_wall = (0..6).all(|k| self.get_fg(lx + dir, ly - k).is_solid());
                        let real_ceil = (0..6).all(|k| self.get_fg(lx - dir * k, ly + 1).is_solid());
                        if !real_wall || !real_ceil {
                            continue;
                        }
                        let ch = hash(&[seed, 0xE1, (lx / 12) as u64, (ly / 12) as u64]);
                        if (ch % 1000) as f32 / 1000.0 >= cfg.webs {
                            continue;
                        }
                        let span = 9 + (ch % 7) as i32;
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

        // 5. Prune any tiny detached masonry crumbs left floating after roof
        //    collapse (BFS from all grounded/edge-connected solid cells).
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
        // Also anchor anything touching `Keep` (natural terrain/rock).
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
    moss: f32,
    vines: f32,
    glow_vines: bool,
    webs: f32,
    charred: bool,
}

// ---------------------------------------------------------------------------
// Tier 1 & 2 Dark-Fantasy Site Builders
// ---------------------------------------------------------------------------

/// 1. The Ruined Hearth-Chapel (Start Valley Sanctuary).
/// Replaces the boxy village row with a warm, atmospheric ruined gothic chapel
/// & timber lean-to beside spawn: rose stained-glass window casting colored
/// daylight, flickering hearth & campfire, Guide/Smith/Merchant/Healer, room
/// to rebuild/expand, and a hidden cracked-stone cellar below.
fn build_sanctuary(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 310;
    let h = 215;
    let ground = surface(cx);
    let y_floor = 58;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    // Chapel nave (left/center: 34..206) + timber smithing cloister (206..278).
    let (nx0, nx1) = (34, 206);
    let (cx0, cx1) = (206, 278);
    let nave_top = y_floor + 102;
    let cloister_top = y_floor + 72;

    c.foundation(nx0 - 10, cx1 + 8, y_floor, SiteMat::Ashlar, surface);

    // Hidden cellar under the nave (cracked stone hatch in floor!).
    c.vaulted_chamber(nx0 + 20, 12, nx1 - 24, y_floor + 2, 7, 14, SiteMat::CryptStone, SiteMat::StoneWall);
    // Cracked hatch in the chapel floor leading down into the cellar.
    c.rect_fg(nx0 + 78, y_floor - 7, nx0 + 98, y_floor, SiteMat::CrackedStone);
    c.platform(nx0 + 74, nx0 + 102, y_floor - 26);
    c.spawn(nx0 + 48, 20, Spawn::Chest);
    c.spawn(nx0 + 122, 20, Spawn::Prop("candle"));
    c.marker(nx0 + 88, 22, SiteMarkerKind::Lore("sanctuary_cellar"));

    // Main Chapel Nave: spacious 156×96 vaulted stone sanctuary.
    c.vaulted_chamber(nx0, y_floor - 4, nx1, nave_top, 8, 22, SiteMat::Ashlar, SiteMat::StoneWall);
    // Stepped gothic buttresses on exterior walls.
    c.buttress(nx0 - 1, y_floor, 86, -1, 14, SiteMat::Ashlar);
    c.buttress(nx1, y_floor, 86, 1, 12, SiteMat::Ashlar);

    // Steep pitched roof over the chapel nave (will suffer partial ruin on east side).
    c.pitched_roof(nx0 - 2, nx1 + 2, nave_top - 4, 48, 10, SiteMat::RoofTiles, SiteMat::StoneWall, SiteMat::Timber);

    // Background columns dividing the nave rhythmically.
    c.bg_pillar(nx0 + 42, y_floor, nave_top - 10, 4, SiteMat::Ashlar, SiteMat::CryptStone);
    c.bg_pillar(nx1 - 42, y_floor, nave_top - 10, 4, SiteMat::Ashlar, SiteMat::CryptStone);

    // Centerpiece Rose Stained-Glass Window + two flanking tall lancets!
    let ncx = (nx0 + nx1) / 2;
    c.rose_window(ncx, y_floor + 74, 21, SiteMat::Ashlar, SiteMat::RoseGlass);
    c.lancet_window(nx0 + 25, y_floor + 26, 7, 46, SiteMat::Ashlar, SiteMat::StainedGlass);
    c.lancet_window(nx1 - 25, y_floor + 26, 7, 46, SiteMat::Ashlar, SiteMat::StainedGlass);

    // Generous 56-cell-tall arched doorways (west entry + east passage to cloister).
    c.pointed_arch_cut(nx0 + 4, y_floor, 10, 38, 56, SiteMat::Keep);
    c.pointed_arch_cut(nx1 - 4, y_floor, 10, 38, 56, SiteMat::StoneWall);
    // Stone porch steps outside the west entrance.
    c.rect(nx0 - 26, y_floor - 5, nx0, y_floor, SiteMat::Cobblestone, SiteMat::Keep);

    // East Cloister / Timber Smithing Lean-To (open arched courtyard).
    c.rect(cx0, y_floor, cx1, cloister_top, SiteMat::Air, SiteMat::WoodWall);
    c.rect(cx0, y_floor - 4, cx1, y_floor, SiteMat::Cobblestone, SiteMat::Ashlar);
    c.rect(cx1 - 7, y_floor, cx1, cloister_top, SiteMat::Ashlar, SiteMat::Ashlar);
    c.pointed_arch_cut(cx1 - 4, y_floor, 9, 36, 54, SiteMat::Keep);
    c.lancet_window((cx0 + cx1) / 2, y_floor + 22, 10, 36, SiteMat::Timber, SiteMat::LeadedGlass);
    // Sloped lean-to roof from chapel wall down to east pillar.
    for lx in (cx0 - 2)..=(cx1 + 8) {
        let t = (lx - cx0).max(0) as f32 / (cx1 - cx0 + 8).max(1) as f32;
        let top = cloister_top + 14 - (t * 20.0) as i32;
        for ly in (top - 5)..=top {
            c.set(lx, ly, if ly == top - 5 { SiteMat::Timber } else { SiteMat::RoofTiles }, SiteMat::RoofTiles);
        }
    }

    // Sanctuary inhabitants, warm hearth, campfire & stations.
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

    // Gentle weathering: lived-in ruin, roof slightly worn, mossy eaves.
    c.weather(seed, Weather { collapse: 0.14, collapse_y0: nave_top - 4, wear: 0.25, moss: 0.30, vines: 0.035, glow_vines: false, webs: 0.08, charred: false });
    c.finish(SiteKind::Sanctuary, (cx, ground), 0.10, 0.16)
}

/// 2. The Undertower (Colossal Sealed Spire Base at the Valley's Edge).
/// Unmistakable dark-fantasy horizon landmark: battered ashlar & crypt-stone
/// monument rising 450+ cells skyward with flying buttresses, rose & lancet
/// stained-glass windows, shattered gothic pinnacle crown, sunken sentry
/// forecourt, and a monumental sealed obsidian gatehouse.
fn build_undertower(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 410;
    let h = 560;
    let ground = surface(cx);
    let y_floor = 64;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    let tcx = w / 2;
    // Broad monumental plinth + outer ruined courtyard walls.
    c.foundation(26, w - 26, y_floor, SiteMat::CryptStone, surface);
    c.rect(26, y_floor - 8, w - 26, y_floor, SiteMat::Ashlar, SiteMat::CryptStone);

    // Ruined outer courtyard gate piers.
    for side in [-1i32, 1] {
        let px = if side < 0 { 34 } else { w - 50 };
        c.rect(px, y_floor, px + 16, y_floor + 56, SiteMat::Ashlar, SiteMat::Ashlar);
        c.battlement(px - 2, px + 18, y_floor + 56, 6, 4, 8, SiteMat::Ashlar);
    }

    // Core Tower Shaft: narrows gracefully in 3 monumental ashlar/crypt-stone tiers!
    // Tier 1 (Base Hall): 192 wide × 152 tall
    let (b0, b1) = (tcx - 96, tcx + 96);
    let t1_top = y_floor + 152;
    c.vaulted_chamber(b0, y_floor - 4, b1, t1_top, 14, 28, SiteMat::CryptStone, SiteMat::StoneWall);
    c.buttress(b0 - 1, y_floor, 156, -1, 36, SiteMat::Ashlar);
    c.buttress(b1, y_floor, 156, 1, 36, SiteMat::Ashlar);

    // Open side arched entrances punched cleanly all the way through both
    // outer buttresses so you can walk straight into the vestibule!
    c.pointed_arch_cut(b0 - 10, y_floor, 26, 40, 58, SiteMat::Keep);
    c.pointed_arch_cut(b1 + 10, y_floor, 26, 40, 58, SiteMat::Keep);
    // Re-frame the interior entry arches nicely.
    c.pointed_arch_cut(b0 + 7, y_floor, 14, 42, 60, SiteMat::StoneWall);
    c.pointed_arch_cut(b1 - 7, y_floor, 14, 42, 60, SiteMat::StoneWall);

    // Monumental SEALED Obsidian Gatehouse at the tower base (front & center).
    c.pointed_arch_frame(tcx, y_floor, 28, 46, 74, 8, SiteMat::Ashlar, SiteMat::Obsidian);
    for dx in -24..=24 {
        if let Some(top) = Canvas::arch_y(dx, 24, 44, 68) {
            for dy in 0..top {
                let rune_seam = dx.abs() <= 2 && dy > 16 && dy < 54 && (dy % 6 != 0);
                c.set_fg(tcx + dx, y_floor + dy, if rune_seam { SiteMat::Crystal } else { SiteMat::Obsidian });
            }
        }
    }
    c.rose_window(tcx, y_floor + 110, 22, SiteMat::Ashlar, SiteMat::RoseGlass);

    // Tier 2 (Mid Spire — Observatories & Combat Gallery): 148 wide × 156 tall
    let (m0, m1) = (tcx - 74, tcx + 74);
    let t2_top = t1_top + 156;
    c.vaulted_chamber(m0, t1_top - 8, m1, t2_top, 12, 24, SiteMat::CryptStone, SiteMat::StoneWall);
    c.buttress(m0 - 1, t1_top - 4, 128, -1, 22, SiteMat::Ashlar);
    c.buttress(m1, t1_top - 4, 128, 1, 22, SiteMat::Ashlar);
    // Open wind-swept gothic arches on Tier 2 for grapplers & climbers.
    c.pointed_arch_cut(m0 + 2, t1_top + 4, 16, 36, 54, SiteMat::Keep);
    c.pointed_arch_cut(m1 - 2, t1_top + 4, 16, 36, 54, SiteMat::Keep);
    c.lancet_window(tcx - 32, t1_top + 28, 8, 74, SiteMat::Ashlar, SiteMat::StainedGlass);
    c.lancet_window(tcx, t1_top + 36, 10, 84, SiteMat::Ashlar, SiteMat::RoseGlass);
    c.lancet_window(tcx + 32, t1_top + 28, 8, 74, SiteMat::Ashlar, SiteMat::StainedGlass);
    c.platform(m0 + 18, m1 - 18, t1_top + 68);

    // Tier 3 (Upper Shattered Crown with Gothic Corner Pinnacles): 112 wide × 134 tall
    let (u0, u1) = (tcx - 56, tcx + 56);
    let t3_top = t2_top + 134;
    c.vaulted_chamber(u0, t2_top - 8, u1, t3_top, 10, 18, SiteMat::CryptStone, SiteMat::StoneWall);
    c.battlement(u0 - 6, u1 + 6, t3_top, 9, 7, 14, SiteMat::Ashlar);
    // Pointed gothic corner spires rising above the crown (one shattered shorter).
    for (px, ph) in [(u0 + 2, 42), (u1 - 2, 26)] {
        for dy in 0..ph {
            let hw = ((ph - dy) * 7 / ph).max(1);
            for dx in -hw..=hw {
                c.set(px + dx, t3_top + dy, SiteMat::Ashlar, SiteMat::Ashlar);
            }
        }
    }
    c.lancet_window(tcx - 20, t2_top + 20, 6, 62, SiteMat::Ashlar, SiteMat::StainedGlass);
    c.lancet_window(tcx + 20, t2_top + 20, 6, 62, SiteMat::Ashlar, SiteMat::StainedGlass);
    // Open stairwell hatch from Tier 2 up into Tier 3 crown.
    c.rect_fg(tcx - 16, t2_top - 10, tcx + 16, t2_top + 6, SiteMat::Air);
    c.platform(tcx - 20, tcx + 20, t2_top - 2);
    c.platform(u0 + 16, u1 - 16, t2_top + 54);
    // Exterior ruined climbable stone ledges on the tower flanks.
    c.rect(b0 - 30, y_floor + 84, b0 - 8, y_floor + 92, SiteMat::Ashlar, SiteMat::Keep);
    c.rect(b1 + 8, y_floor + 116, b1 + 30, y_floor + 124, SiteMat::Ashlar, SiteMat::Keep);

    // Spawns & Lore markers.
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

    c.weather(seed, Weather { collapse: 0.34, collapse_y0: t3_top - 24, wear: 0.30, moss: 0.28, vines: 0.04, glow_vines: false, webs: 0.22, charred: true });
    c.finish(SiteKind::Undertower, (cx, ground), 0.14, 0.22)
}

/// 3. The Abandoned Haunted Mansion (Large Multi-Wing Gothic Combat Site).
/// ~596 × 450 cells: Twin steeply pitched gabled wings, soaring central gothic
/// clock/bell spire, spacious 124-cell-tall combat halls (Grand Foyer, Ballroom,
/// Library Gallery), smoothly walkable staircases, secret illusory alcove, and
/// a Dread Vault cellar below guarded by a Dread Knight.
fn build_haunted_mansion(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 596;
    let h = 456;
    let ground = surface(cx);
    let y_floor = 128;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    let mcx = w / 2;
    let (wx0, wx1) = (32, 226);
    let (fx0, fx1) = (226, 370);
    let (ex0, ex1) = (370, 564);
    let floor2_y = y_floor + 124;

    c.foundation(wx0 - 12, ex1 + 12, y_floor, SiteMat::Ashlar, surface);

    // --- Subterranean Dread Cellar / Crypt (410 wide × 104 tall) ---
    let (cx0, cx1) = (96, 500);
    let cy0 = 18;
    c.vaulted_chamber(cx0, cy0, cx1, y_floor + 2, 10, 20, SiteMat::CryptStone, SiteMat::StoneWall);
    c.bg_pillar(cx0 + 82, cy0 + 10, y_floor - 8, 5, SiteMat::CryptStone, SiteMat::Ashlar);
    c.bg_pillar(mcx, cy0 + 10, y_floor - 8, 5, SiteMat::CryptStone, SiteMat::Ashlar);
    c.bg_pillar(cx1 - 82, cy0 + 10, y_floor - 8, 5, SiteMat::CryptStone, SiteMat::Ashlar);
    // Secret room behind a `FalseAshlar` wall on the far west of the cellar!
    c.vaulted_chamber(36, cy0, cx0 + 10, y_floor - 16, 8, 12, SiteMat::CryptStone, SiteMat::StoneWall);
    c.rect_fg(cx0, cy0 + 10, cx0 + 10, cy0 + 58, SiteMat::FalseAshlar);
    c.spawn(62, cy0 + 10, Spawn::Chest);
    c.spawn(74, cy0 + 10, Spawn::Prop("candle"));
    // Stairwell descending from East Library into the Dread Cellar.
    c.rect_fg(ex0 + 26, y_floor - 10, ex0 + 78, y_floor + 4, SiteMat::Air);
    c.stair_run(ex0 + 28, y_floor - 2, ex0 + 96, cy0 + 14, SiteMat::CryptStone);
    c.spawn(mcx - 50, cy0 + 10, Spawn::Creature("dread_knight"));
    c.spawn(cx0 + 40, cy0 + 10, Spawn::Prop("candle"));
    c.spawn(cx1 - 40, cy0 + 10, Spawn::Prop("candle"));
    c.spawn(cx0 + 115, cy0 + 10, Spawn::Chest);
    c.marker(mcx, cy0 + 14, SiteMarkerKind::Lore("mansion_crypt"));

    // --- Ground Floor (Generous 116-cell ceiling height for full combat!) ---
    c.vaulted_chamber(wx0, y_floor - 4, wx1, floor2_y, 8, 20, SiteMat::Ashlar, SiteMat::Plaster);
    c.vaulted_chamber(fx0 - 4, y_floor - 4, fx1 + 4, floor2_y + 20, 8, 22, SiteMat::Ashlar, SiteMat::StoneWall);
    c.vaulted_chamber(ex0, y_floor - 4, ex1, floor2_y, 8, 20, SiteMat::Ashlar, SiteMat::WoodWall);

    // Tall arched exterior doors & interior archways (58 cells tall!).
    c.pointed_arch_cut(wx0 + 4, y_floor, 10, 40, 58, SiteMat::Keep);
    c.pointed_arch_cut(ex1 - 4, y_floor, 10, 40, 58, SiteMat::Keep);
    c.pointed_arch_cut(fx0, y_floor, 14, 42, 64, SiteMat::StoneWall);
    c.pointed_arch_cut(fx1, y_floor, 14, 42, 64, SiteMat::StoneWall);
    c.rect(wx0 - 24, y_floor - 5, wx0, y_floor, SiteMat::Cobblestone, SiteMat::Keep);
    c.rect(ex1, y_floor - 5, ex1 + 24, y_floor, SiteMat::Cobblestone, SiteMat::Keep);

    // Windows & architectural richness across ground floor.
    c.lancet_window(wx0 + 54, y_floor + 28, 9, 60, SiteMat::Ashlar, SiteMat::StainedGlass);
    c.lancet_window(wx0 + 118, y_floor + 28, 9, 60, SiteMat::Ashlar, SiteMat::StainedGlass);
    c.lancet_window(ex0 + 62, y_floor + 28, 9, 60, SiteMat::Timber, SiteMat::LeadedGlass);
    c.lancet_window(ex0 + 128, y_floor + 28, 9, 60, SiteMat::Timber, SiteMat::LeadedGlass);
    c.rose_window(mcx, y_floor + 86, 20, SiteMat::Ashlar, SiteMat::RoseGlass);

    // Background colonnade + chandelier combat platforms.
    c.bg_pillar(wx0 + 86, y_floor, floor2_y - 8, 4, SiteMat::Ashlar, SiteMat::CryptStone);
    c.platform(wx0 + 44, wx0 + 104, y_floor + 54);
    c.platform(wx0 + 120, wx1 - 24, y_floor + 54);
    c.platform(ex0 + 30, ex1 - 30, y_floor + 58);

    // Grand Foyer twin staircases rising to the second floor gallery.
    c.stair_run(mcx - 52, y_floor + 4, mcx - 12, y_floor + 58, SiteMat::Planks);
    c.stair_run(mcx + 52, y_floor + 4, mcx + 12, y_floor + 58, SiteMat::Planks);
    c.platform(mcx - 22, mcx + 22, y_floor + 56);
    c.platform(fx0 + 10, mcx - 16, y_floor + 98);
    c.platform(mcx + 16, fx1 - 10, y_floor + 98);

    // --- Second Floor & Steep Twin Gable Roofs + Soaring Central Bell Spire ---
    let attic_top = floor2_y + 84;
    // Tall brick chimneys drawn BEFORE roof so roof tiles tuck naturally around them.
    c.rect(wx0 + 18, floor2_y + 10, wx0 + 32, floor2_y + 92, SiteMat::Brick, SiteMat::Brick);
    c.rect(ex1 - 32, floor2_y + 10, ex1 - 18, floor2_y + 92, SiteMat::Brick, SiteMat::Brick);

    // Steep tiled gable roofs over both wings.
    c.pitched_roof(wx0 - 4, wx1 + 4, floor2_y - 4, 78, 12, SiteMat::RoofTiles, SiteMat::WoodWall, SiteMat::Timber);
    c.pitched_roof(ex0 - 4, ex1 + 4, floor2_y - 4, 78, 12, SiteMat::RoofTiles, SiteMat::WoodWall, SiteMat::Timber);
    // Carve attic chambers strictly UNDERNEATH the roof slope (zero blocky overhang!).
    for (ax0, ax1) in [(wx0, wx1), (ex0, ex1)] {
        for lx in (ax0 + 14)..(ax1 - 14) {
            let ceil = Canvas::roof_underside(ax0 - 4, ax1 + 4, floor2_y - 4, 78, 12, lx);
            for ly in floor2_y..ceil {
                c.set(lx, ly, SiteMat::Air, SiteMat::WoodWall);
            }
        }
    }
    c.lancet_window((wx0 + wx1) / 2, floor2_y + 10, 6, 30, SiteMat::Timber, SiteMat::LeadedGlass);
    c.lancet_window((ex0 + ex1) / 2, floor2_y + 10, 6, 30, SiteMat::Timber, SiteMat::LeadedGlass);

    // Central Gothic Clock/Bell Spire soaring cleanly to a sharp needle peak!
    let (sx0, sx1) = (fx0 + 18, fx1 - 18);
    c.vaulted_chamber(sx0, floor2_y - 4, sx1, attic_top + 22, 8, 16, SiteMat::Ashlar, SiteMat::StoneWall);
    c.pitched_roof(sx0 - 4, sx1 + 4, attic_top + 18, 86, 8, SiteMat::RoofTiles, SiteMat::StoneWall, SiteMat::Timber);
    c.rose_window(mcx, floor2_y + 52, 16, SiteMat::Ashlar, SiteMat::RoseGlass);
    // Connect foyer → spire → both upper attics cleanly inside the roof slopes.
    c.rect_fg(mcx - 18, floor2_y - 8, mcx + 18, floor2_y + 4, SiteMat::Air);
    c.platform(mcx - 20, mcx + 20, floor2_y);
    c.rect(sx0, floor2_y, sx0 + 8, floor2_y + 24, SiteMat::Air, SiteMat::WoodWall);
    c.rect(sx1 - 8, floor2_y, sx1, floor2_y + 24, SiteMat::Air, SiteMat::WoodWall);
    c.buttress(wx0 - 1, y_floor, 108, -1, 14, SiteMat::Ashlar);
    c.buttress(ex1, y_floor, 108, 1, 14, SiteMat::Ashlar);

    // Mansion encounters, candles & treasure.
    c.spawn(wx0 + 74, y_floor, Spawn::Creature("armored_skeleton"));
    c.spawn(wx0 + 142, y_floor, Spawn::Creature("skeleton_archer"));
    c.spawn(mcx, y_floor, Spawn::Creature("skeleton_mage"));
    c.spawn(ex0 + 96, y_floor, Spawn::Creature("necromancer"));
    c.spawn(mcx, floor2_y + 18, Spawn::Creature("chain_wraith"));
    c.spawn(wx0 + 96, floor2_y + 2, Spawn::Chest);
    c.spawn(ex1 - 74, floor2_y + 2, Spawn::Creature("vampire_bat"));
    c.spawn(ex0 + 92, floor2_y + 2, Spawn::Chest);
    c.spawn(wx0 + 38, y_floor, Spawn::Prop("candle"));
    c.spawn(mcx - 42, y_floor, Spawn::Prop("candle"));
    c.spawn(mcx + 42, y_floor, Spawn::Prop("candle"));
    c.spawn(ex1 - 38, y_floor, Spawn::Prop("candle"));
    c.marker(ex0 + 115, y_floor + 4, SiteMarkerKind::Lore("mansion_study"));

    c.weather(seed, Weather { collapse: 0.16, collapse_y0: floor2_y + 40, wear: 0.28, moss: 0.32, vines: 0.045, glow_vines: false, webs: 0.30, charred: false });
    c.finish(SiteKind::HauntedMansion, (cx, ground), 0.14, 0.22)
}

/// 4. Roadside Mossy Wayshrine (Small Overworld Micro-Landmark).
fn build_wayshrine(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 108;
    let h = 120;
    let ground = surface(cx);
    let y_floor = 34;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    let scx = w / 2;
    c.foundation(16, w - 16, y_floor, SiteMat::Ashlar, surface);
    // Stepped stone dais.
    c.rect(16, y_floor - 4, w - 16, y_floor, SiteMat::Cobblestone, SiteMat::Ashlar);
    c.rect(24, y_floor, w - 24, y_floor + 5, SiteMat::Ashlar, SiteMat::Ashlar);
    // Solid shrine body with carved gothic pointed arch niche & flush cornice.
    c.rect(scx - 25, y_floor + 5, scx + 25, y_floor + 64, SiteMat::Ashlar, SiteMat::Ashlar);
    c.pointed_arch_cut(scx, y_floor + 5, 17, 34, 52, SiteMat::StoneWall);
    c.pitched_roof(scx - 26, scx + 26, y_floor + 62, 22, 6, SiteMat::RoofTiles, SiteMat::StoneWall, SiteMat::Ashlar);
    // Hidden shallow offering niche under cracked stone!
    c.rect(scx - 14, y_floor - 20, scx + 14, y_floor - 4, SiteMat::Air, SiteMat::StoneWall);
    c.rect(scx - 18, y_floor - 24, scx + 18, y_floor - 20, SiteMat::CryptStone, SiteMat::CryptStone);
    c.rect_fg(scx - 10, y_floor - 4, scx + 10, y_floor + 5, SiteMat::CrackedStone);
    if hash(&[seed, 0x54, cx as u64]).is_multiple_of(2) {
        c.spawn(scx, y_floor - 19, Spawn::Chest);
    }

    c.spawn(scx - 12, y_floor + 5, Spawn::Prop("candle"));
    c.spawn(scx + 12, y_floor + 5, Spawn::Prop("candle"));
    c.marker(scx, y_floor + 8, SiteMarkerKind::Shrine);
    c.marker(scx, y_floor + 12, SiteMarkerKind::Lore("wayshrine"));

    c.weather(seed, Weather { collapse: 0.22, collapse_y0: y_floor + 64, wear: 0.35, moss: 0.45, vines: 0.08, glow_vines: false, webs: 0.20, charred: false });
    c.finish(SiteKind::Wayshrine, (cx, ground), 0.18, 0.24)
}

/// 5. Crumbling Watchtower (Vertical Overworld Climbing & Combat Ruin).
fn build_watchtower(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 152;
    let h = 264;
    let ground = surface(cx);
    let y_floor = 54;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    let tcx = w / 2;
    let (tx0, tx1) = (tcx - 42, tcx + 42);
    let top_y = y_floor + 178;

    c.foundation(tx0 - 12, tx1 + 12, y_floor, SiteMat::Ashlar, surface);
    // Basement vault below floor.
    c.vaulted_chamber(tx0, 12, tx1, y_floor + 2, 7, 10, SiteMat::CryptStone, SiteMat::StoneWall);
    c.rect_fg(tcx - 10, y_floor - 6, tcx + 10, y_floor + 2, SiteMat::CrackedStone);
    c.spawn(tcx, 20, Spawn::Chest);
    c.spawn(tcx - 18, 20, Spawn::Creature("skeleton"));

    // Tall hollow stone tower shaft + buttresses + crenellated crown.
    c.rect(tx0, y_floor, tx1, top_y, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(tx0 + 8, y_floor, tx1 - 8, top_y, SiteMat::Air, SiteMat::StoneWall);
    c.buttress(tx0 - 1, y_floor, 74, -1, 14, SiteMat::Ashlar);
    c.buttress(tx1, y_floor, 74, 1, 14, SiteMat::Ashlar);
    c.battlement(tx0 - 6, tx1 + 6, top_y, 8, 6, 12, SiteMat::Ashlar);

    // Tall arched doorway on ground floor (52 cells tall).
    c.pointed_arch_cut(tx0 + 4, y_floor, 9, 36, 52, SiteMat::Keep);
    c.pointed_arch_cut(tx1 - 4, y_floor, 9, 36, 52, SiteMat::Keep);
    // Interior staggered combat/climb platforms + arrow-slit lancets.
    c.platform(tx0 + 10, tcx + 10, y_floor + 46);
    c.platform(tcx - 10, tx1 - 10, y_floor + 94);
    c.platform(tx0 + 10, tcx + 12, y_floor + 140);
    c.lancet_window(tcx, y_floor + 60, 4, 26, SiteMat::Ashlar, SiteMat::LeadedGlass);
    c.lancet_window(tcx, y_floor + 114, 4, 26, SiteMat::Ashlar, SiteMat::LeadedGlass);

    c.spawn(tcx + 12, y_floor, Spawn::Prop("candle"));
    c.spawn(tcx - 14, y_floor + 98, Spawn::Creature("skeleton_archer"));
    c.spawn(tcx, top_y + 2, Spawn::Chest);
    c.marker(tcx, y_floor + 4, SiteMarkerKind::Lore("watchtower"));

    c.weather(seed, Weather { collapse: 0.42, collapse_y0: top_y - 26, wear: 0.36, moss: 0.38, vines: 0.06, glow_vines: false, webs: 0.30, charred: false });
    c.finish(SiteKind::Watchtower, (cx, ground), 0.20, 0.26)
}

/// 6. Abandoned Ruined Hovel (Half-Collapsed Timber & Stone Cottage).
fn build_ruined_hovel(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 176;
    let h = 132;
    let ground = surface(cx);
    let y_floor = 32;
    let x0 = cx - w / 2;
    let y0 = ground - y_floor;
    let mut c = Canvas::new(x0, y0, w, h);

    let (hx0, hx1) = (26, 150);
    let eave = y_floor + 64;

    c.foundation(hx0 - 8, hx1 + 8, y_floor, SiteMat::Cobblestone, surface);
    c.rect(hx0, y_floor - 4, hx1, eave, SiteMat::Timber, SiteMat::WoodWall);
    // Stone lower wainscot + plaster interior.
    c.rect(hx0, y_floor, hx0 + 7, y_floor + 32, SiteMat::Cobblestone, SiteMat::Cobblestone);
    c.rect(hx1 - 7, y_floor, hx1, y_floor + 32, SiteMat::Cobblestone, SiteMat::Cobblestone);
    c.rect(hx0 + 7, y_floor, hx1 - 7, eave - 4, SiteMat::Air, SiteMat::Plaster);
    c.rect(hx0 + 7, y_floor, hx1 - 7, y_floor + 24, SiteMat::Air, SiteMat::WoodWall);

    c.pitched_roof(hx0 - 2, hx1 + 2, eave - 4, 34, 8, SiteMat::RoofTiles, SiteMat::WoodWall, SiteMat::Timber);
    // Brick chimney rising on one side.
    c.rect(hx1 - 24, y_floor, hx1 - 12, eave + 38, SiteMat::Brick, SiteMat::Brick);
    c.rect(hx1 - 22, y_floor, hx1 - 14, y_floor + 18, SiteMat::Air, SiteMat::Brick);

    // Tall doorway + broken leaded window.
    c.pointed_arch_cut(hx0 + 3, y_floor, 8, 36, 48, SiteMat::Keep);
    c.lancet_window((hx0 + hx1) / 2 - 8, y_floor + 20, 8, 28, SiteMat::Timber, SiteMat::LeadedGlass);

    c.spawn(hx0 + 52, y_floor, Spawn::Chest);
    c.spawn(hx0 + 82, y_floor, Spawn::Creature(if hash(&[seed, 0x70, cx as u64]).is_multiple_of(3) { "zombie_warlock" } else { "zombie" }));
    c.spawn(hx1 - 36, y_floor, Spawn::Prop("candle"));
    c.marker(hx0 + 68, y_floor + 4, SiteMarkerKind::Lore("ruined_hovel"));

    let charred = hash(&[seed, 0x71, cx as u64]).is_multiple_of(3);
    c.weather(seed, Weather { collapse: 0.48, collapse_y0: eave - 10, wear: 0.35, moss: 0.34, vines: 0.05, glow_vines: false, webs: 0.30, charred });
    c.finish(SiteKind::RuinedHovel, (cx, ground), 0.16, 0.24)
}

/// 7. Broken Ancient Stone Viaduct / Bridge.
fn build_broken_bridge(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let w = 248;
    let h = 148;
    let left_y = surface(cx - 104);
    let right_y = surface(cx + 104);
    let deck_world = left_y.max(right_y) + 18;
    let deck_ly = 96;
    let x0 = cx - w / 2;
    let y0 = deck_world - deck_ly;
    let mut c = Canvas::new(x0, y0, w, h);

    // Three heavy piers sunk deep into the terrain beneath the bridge.
    for px in [16, 112, 208] {
        c.foundation(px, px + 24, deck_ly, SiteMat::Ashlar, surface);
    }
    // Bridge deck + low stone parapet.
    c.rect(8, deck_ly - 12, w - 8, deck_ly, SiteMat::Ashlar, SiteMat::Ashlar);
    c.rect(12, deck_ly, w - 12, deck_ly + 8, SiteMat::Cobblestone, SiteMat::Keep);
    // Graceful pointed stone arches beneath both spans, carving strictly ABOVE
    // natural ground so the hillside curves organically under the viaduct!
    c.pointed_arch_frame(76, 16, 36, 48, 72, 8, SiteMat::Ashlar, SiteMat::Keep);
    c.pointed_arch_frame(172, 16, 36, 48, 72, 8, SiteMat::Ashlar, SiteMat::Keep);
    for acx in [76i32, 172] {
        for dx in -34i32..=34 {
            let lx = acx + dx;
            let ground_ly = (surface(x0 + lx) - y0).max(8);
            if let Some(top) = Canvas::arch_y(dx, 34, 52, 74) {
                for dy in (ground_ly - 12).max(0)..top {
                    let ly = 12 + dy;
                    if ly >= ground_ly {
                        c.set(lx, ly, SiteMat::Air, SiteMat::Keep);
                    }
                }
            }
        }
    }
    // Deliberately break the center span into a dramatic grapple/jump gap!
    for lx in 108i32..140 {
        let d = (lx - 124).abs();
        let cut = 18 - d / 2;
        for ly in (deck_ly - cut).max(deck_ly - 18)..=(deck_ly + 10) {
            c.set(lx, ly, SiteMat::Air, SiteMat::Keep);
        }
    }
    // Drop fallen bridge rubble directly onto the broken central pier top.
    for lx in 114i32..134 {
        let d = (lx - 124).abs() as f32 / 11.0;
        let mh = (6.0f32 * (1.0 - d * d)).max(0.0) as i32;
        if let Some(pier_y) = (10..deck_ly).rev().find(|&y| c.get_fg(lx, y).is_solid()) {
            for dy in 1..=mh {
                c.set_fg(lx, pier_y + dy, SiteMat::Gravel);
            }
        }
    }
    c.spawn(76, (surface(x0 + 76) - y0).clamp(8, deck_ly - 20), Spawn::Chest);
    c.spawn(172, (surface(x0 + 172) - y0).clamp(8, deck_ly - 20), Spawn::Creature("skeleton"));
    c.spawn(40, deck_ly + 8, Spawn::Prop("candle"));
    c.spawn(w - 40, deck_ly + 8, Spawn::Prop("candle"));

    c.weather(seed, Weather { collapse: 0.20, collapse_y0: deck_ly - 4, wear: 0.35, moss: 0.45, vines: 0.09, glow_vines: false, webs: 0.12, charred: false });
    c.finish(SiteKind::BrokenBridge, (cx, deck_world), 0.18, 0.24)
}

/// 8. Subterranean Sunken Optical Vault (Huge Cavern Combat & Puzzle Sanctum).
/// ~390 × 230 cells: Shifts architectural tone to older, grander Builder/ancient
/// geometry — tall vaulted slate & ashlar cathedral hall, refracting crystal
/// lancets, flooded lower cistern basin, elevated combat walkways, glowing vines,
/// and a hidden treasure vault behind an illusory wall.
fn build_sunken_vault(seed: u64, cx: i32, cy: i32) -> Site {
    let w = 392;
    let h = 232;
    let x0 = cx - w / 2;
    let y0 = cy - h / 2;
    let mut c = Canvas::new(x0, y0, w, h);

    let vcx = w / 2;
    let basin_floor = 26;
    let water_level = 64;
    let walkway_y = 84;
    let vault_top = h - 18;

    // Outer vaulted stone hall (348 wide × 188 tall interior!) in tiled CryptStone.
    c.vaulted_chamber(14, 14, w - 14, vault_top, 12, 34, SiteMat::CryptStone, SiteMat::StoneWall);

    // Tall colonnade of background pillars + refracting crystal lancets!
    for px in [74, 134, 258, 318] {
        c.bg_pillar(px, basin_floor, vault_top - 16, 6, SiteMat::Ashlar, SiteMat::CryptStone);
    }
    c.lancet_window(104, walkway_y + 20, 10, 68, SiteMat::Ashlar, SiteMat::Crystal);
    c.lancet_window(288, walkway_y + 20, 10, 68, SiteMat::Ashlar, SiteMat::Crystal);
    c.lancet_window(vcx, walkway_y + 10, 9, 44, SiteMat::Ashlar, SiteMat::Crystal);
    c.rose_window(vcx, vault_top - 40, 21, SiteMat::Ashlar, SiteMat::StainedGlass);

    // Flooded lower cistern basin (draining it reveals the sunken reliquary!).
    for ly in basin_floor..water_level {
        for lx in 44..(w - 44) {
            if c.get_fg(lx, ly) == SiteMat::Air {
                c.set_fg(lx, ly, SiteMat::Water);
            }
        }
    }
    // Stone retaining walls holding the cistern water (weak cracked drain plug on west side!).
    c.rect(26, basin_floor, 44, walkway_y, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(w - 44, basin_floor, w - 26, walkway_y, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect_fg(30, basin_floor + 4, 44, basin_floor + 24, SiteMat::CrackedAshlar);

    // Spacious elevated combat bridge + flanking upper balconies (plenty of pogo/grapple room!).
    c.rect(26, walkway_y - 6, 118, walkway_y, SiteMat::Ashlar, SiteMat::StoneWall);
    c.rect(w - 118, walkway_y - 6, w - 26, walkway_y, SiteMat::Ashlar, SiteMat::StoneWall);
    c.platform(118, w - 118, walkway_y - 4);
    c.platform(60, 148, walkway_y + 52);
    c.platform(w - 148, w - 60, walkway_y + 52);

    // Open arched entry tunnels on left & right walls so caves connect naturally!
    c.pointed_arch_cut(18, walkway_y, 12, 36, 54, SiteMat::StoneWall);
    c.pointed_arch_cut(w - 18, walkway_y, 12, 36, 54, SiteMat::StoneWall);

    // Secret hidden reliquary behind an illusory wall in the upper-right alcove!
    c.rect(w - 64, walkway_y + 52, w - 26, walkway_y + 106, SiteMat::Air, SiteMat::StoneWall);
    c.rect_fg(w - 68, walkway_y + 52, w - 60, walkway_y + 106, SiteMat::FalseAshlar);
    c.spawn(w - 44, walkway_y + 54, Spawn::Chest);

    // Sunken chest on the cistern floor + upper sanctuary guardian!
    c.spawn(vcx, basin_floor + 2, Spawn::Chest);
    c.spawn(vcx, walkway_y + 2, Spawn::Creature("fallen_templar"));
    c.spawn(96, walkway_y + 56, Spawn::Creature("skeleton_mage"));
    c.spawn(w - 96, walkway_y + 56, Spawn::Creature("skeleton_archer"));
    c.spawn(58, walkway_y, Spawn::Prop("candle"));
    c.spawn(w - 58, walkway_y, Spawn::Prop("candle"));
    c.marker(vcx, walkway_y + 4, SiteMarkerKind::Puzzle("flooded_cistern"));
    c.marker(vcx, basin_floor + 6, SiteMarkerKind::Lore("sunken_vault"));

    c.weather(seed, Weather { collapse: 0.0, collapse_y0: h, wear: 0.25, moss: 0.38, vines: 0.08, glow_vines: true, webs: 0.25, charred: false });
    c.finish(SiteKind::SunkenVault, (cx, cy), 0.16, 0.24)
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
}

/// Plan all dark-fantasy Sites across the world deterministically.
pub fn plan(ctx: &PlanCtx<'_>) -> Sites {
    let mut rng = Rng::seeded(&[ctx.seed, 0x517E_91A4]);
    let pick_i32 = |r: &mut Rng, lo: i32, hi: i32| lo + (r.next_u32() % (hi - lo).max(1) as u32) as i32;
    let mut out: Vec<Site> = Vec::new();
    let at = |x: i32| ctx.surface[x.clamp(0, ctx.width - 1) as usize];
    let dry = |x0: i32, x1: i32| {
        let a = x0.clamp(0, ctx.width - 1) as usize;
        let b = x1.clamp(0, ctx.width - 1) as usize;
        (a..=b).step_by(6).all(|i| ctx.water[i] == 0 && ctx.biomes[i] != Biome::Ocean)
    };
    let flat_enough = |cx: i32, half: i32, max_slope: i32| {
        let y0 = at(cx);
        (cx - half..=cx + half).step_by(12).all(|x| (at(x) - y0).abs() <= max_slope)
    };
    let clear = |cx: i32, half: i32, list: &[Site]| {
        cx - half > ctx.ocean_w + 300
            && cx + half < ctx.width - ctx.ocean_w - 300
            && !(ctx.taken_x)(cx, half + 80)
            && !list.iter().any(|s| s.kind != SiteKind::SunkenVault && cx + half + 120 > s.x0 && cx - half - 120 < s.x0 + s.w)
    };

    // 1. Start Valley Sanctuary (Ruined Hearth-Chapel on dry ground just past
    //    the spawn's starter tree groves so both groves stay lush).
    let sanc_x = [480, -480, 620, -620, 760, -760]
        .into_iter()
        .map(|d| (ctx.mid + d).clamp(ctx.plain.0 + 190, ctx.plain.1 - 190))
        .find(|&x| dry(x - 165, x + 165) && flat_enough(x, 150, 24))
        .unwrap_or((ctx.mid + 480).clamp(ctx.plain.0 + 190, ctx.plain.1 - 190));
    out.push(build_sanctuary(ctx.seed ^ 0x101, sanc_x, &at));

    // 2. The Undertower (looming Sealed Spire Base at the Dark-Wood rim of the
    //    start valley — visible within a 1–2 min walk from spawn!).
    let tower_candidates = [ctx.start.0 - 220, ctx.start.1 + 220, ctx.mid - 1450, ctx.mid + 1450];
    let mut tower_x = None;
    for base_x in tower_candidates {
        for off in [0, -180, 180, -360, 360, -540, 540] {
            let x = base_x + off;
            if dry(x - 210, x + 210) && flat_enough(x, 180, 48) && clear(x, 210, &out) {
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

    // 3. Abandoned Haunted Mansions (huge multi-wing gothic combat sites in
    //    Forest / DeepForest / Swamp / Plains outside spawn).
    let mansion_target = (ctx.scale.count * 2.5).round().clamp(1.0, 6.0) as usize;
    let mut mansions = 0;
    for _ in 0..mansion_target * 90 {
        if mansions >= mansion_target {
            break;
        }
        let x = pick_i32(&mut rng, ctx.ocean_w + 600, ctx.width - ctx.ocean_w - 600);
        if (x - ctx.mid).abs() < 1100 {
            continue;
        }
        let b = ctx.biomes[x as usize];
        if !matches!(b, Biome::Forest | Biome::DeepForest | Biome::Swamp | Biome::Plains) {
            continue;
        }
        if dry(x - 310, x + 310) && flat_enough(x, 270, 56) && clear(x, 320, &out) {
            out.push(build_haunted_mansion(ctx.seed ^ hash(&[0x303, mansions as u64]), x, &at));
            mansions += 1;
        }
    }

    // 4. Roadside Overworld Ruins (Wayshrines, Watchtowers, Ruined Hovels,
    //    Broken Bridges) strewn organically across all land biomes!
    let ruin_target = (ctx.scale.count * 18.0).round().clamp(8.0, 64.0) as usize;
    let mut ruins = 0;
    for _ in 0..ruin_target * 50 {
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
        let pick = ruins % 4;
        let s = hash(&[ctx.seed, 0x404, ruins as u64]);
        match pick {
            0 if dry(x - 65, x + 65) && flat_enough(x, 54, 24) && clear(x, 80, &out) => {
                out.push(build_wayshrine(s, x, &at));
                ruins += 1;
            }
            1 if dry(x - 90, x + 90) && flat_enough(x, 76, 36) && clear(x, 100, &out) => {
                out.push(build_watchtower(s, x, &at));
                ruins += 1;
            }
            2 if !matches!(b, Biome::Mountains | Biome::Desert | Biome::Tundra) && dry(x - 100, x + 100) && flat_enough(x, 86, 26) && clear(x, 110, &out) => {
                out.push(build_ruined_hovel(s, x, &at));
                ruins += 1;
            }
            3 if !matches!(b, Biome::Mountains | Biome::Tundra) && dry(x - 135, x + 135) && flat_enough(x, 120, 48) && clear(x, 140, &out) => {
                out.push(build_broken_bridge(s, x, &at));
                ruins += 1;
            }
            _ => {}
        }
    }

    // 5. Subterranean Sunken Optical Vaults (deep in Band::Caverns).
    let cav_lo = ctx.band_floors[Band::Caverns as usize] + 240;
    let cav_hi = ctx.band_floors[Band::Underground as usize] - 260;
    if cav_hi > cav_lo + 160 {
        let vault_target = (ctx.scale.count * 2.5).round().clamp(1.0, 6.0) as usize;
        let mut vaults = 0;
        for _ in 0..vault_target * 40 {
            if vaults >= vault_target {
                break;
            }
            let x = pick_i32(&mut rng, ctx.ocean_w + 800, ctx.width - ctx.ocean_w - 800);
            let y = pick_i32(&mut rng, cav_lo, cav_hi);
            let far = !out.iter().filter(|s| s.kind == SiteKind::SunkenVault).any(|s| (s.anchor.0 - x).abs() < 900);
            if far {
                out.push(build_sunken_vault(ctx.seed ^ hash(&[0x505, vaults as u64]), x, y));
                vaults += 1;
            }
        }
    }

    Sites::new(out)
}
