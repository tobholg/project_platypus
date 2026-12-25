//! What the world does to a body in it (SPEC §3.12). One rule for every
//! material, read from its data, so a new material hurts (or doesn't) with no
//! creature code. The game applies it to creatures each tick.

use crate::cell::flags;
use crate::coords::CellPos;
use crate::material::{Kind, MaterialId};
use crate::world::World;

/// Above this (°C), heat hurts: what the body is in (scalding water,
/// steam, a hot cloud)...
pub const HARMFUL_HEAT: i32 = 60;
/// ... and what it only touches (the floor under its feet, a wall beside
/// it) above this: boots and gloves keep off warm rock (the deep's, or what
/// heat soaked into round lava), not rock hot enough to burn.
pub const HARMFUL_CONTACT: i32 = 220;
/// Damage per second per °C above `HARMFUL_HEAT`: lava (1 200 °C) ≈ 114/s,
/// scalding steam (~150 °C) ≈ 9/s.
const HEAT_DAMAGE: f32 = 0.1;
/// Below this (°C) it chills; fully chilled 60 °C further down.
pub const CHILLING_COLD: i32 = -10;
/// Below this (°C) cold also hurts, at `HEAT_DAMAGE` per °C.
pub const HARMFUL_COLD: i32 = -60;

/// What a body overlapping some cells is exposed to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Exposure {
    /// Damage per second from heat: the hottest cell it touches.
    pub heat: f32,
    /// ... and from cold, below `HARMFUL_COLD`: the coldest it's in.
    pub freeze: f32,
    /// Cells contributing heat or flame. A few stray embers give the
    /// player a warning before a sustained burn.
    pub hot_cells: u32,
    /// Lava and damaging cold bypass the grace for incidental heat.
    pub immediate: bool,
    /// Damage per second from corrosives (the worst it touches).
    pub corrosion: f32,
    /// Touching flames or something burning: it catches fire.
    pub ignites: bool,
    /// How much of it touches flames or something burning: the share of its
    /// body's cells that are, one touched just outside counting
    /// `TOUCH_SHARE` (embers underfoot: a little; standing in a fire: a lot).
    pub flames: f32,
    /// What it's getting coated in: the liquid it's in most of, else
    /// anything with a coating it touches (snow). See `MaterialDef::coats`.
    pub coat: Option<MaterialId>,
    /// Share of the body inside liquid.
    pub submerged: f32,
    /// Everything with a coating it's in or touches, and how much of it:
    /// the share of its body's cells inside it, a cell touched outside its
    /// body (snow underfoot) counting `TOUCH_SHARE` of one inside (the
    /// four most).
    pub coats: [Option<(MaterialId, f32)>; 4],
    /// 0..1: how chilled (slowed) the coldest cell it's in makes it (what
    /// it stands on or leans against doesn't count).
    pub cold: f32,
}

/// A coating cell touched just outside a body counts this much of one
/// inside it.
pub const TOUCH_SHARE: f32 = 0.35;

impl World {
    /// Exposure of a body covering the cells from `min` to `max` (inclusive).
    /// It touches the ring of cells around that too (the floor under its
    /// feet, a wall beside it); being in water counts only inside. Worst
    /// cell wins, so a bigger body isn't hurt more.
    pub fn exposure(&self, min: CellPos, max: CellPos) -> Exposure {
        let mats = self.materials();
        let mut e = Exposure::default();
        let mut liquid = 0;
        // Most common coating liquid inside, and any coating touched.
        let mut soaking: Vec<(MaterialId, u32)> = Vec::new();
        let mut touched = None;
        // (Cells of each coating, inside counting 1, touched `TOUCH_SHARE`.)
        let mut coating: Vec<(MaterialId, f32)> = Vec::new();
        let mut flames = 0.0;
        let mut flash = 0;
        for y in min.y - 1..=max.y + 1 {
            for x in min.x - 1..=max.x + 1 {
                let inside = x >= min.x && x <= max.x && y >= min.y && y <= max.y;
                let p = CellPos::new(x, y);
                let Some(c) = self.get(p) else { continue };
                if c.is_air() {
                    continue;
                }
                let ph = mats.phys(c.material);
                let burning = ph.kind == Kind::Fire || c.flags & flags::BURNING != 0;
                if ph.ignites_gas {
                    // Blue flash fire only scorches what it actually envelops.
                    flash += u32::from(inside);
                } else if burning {
                    // Flames set it alight; that does the harm, not their heat.
                    e.ignites = true;
                    e.hot_cells += 1;
                    flames += if inside { 1.0 } else { TOUCH_SHARE };
                } else {
                    let t = self.climate().ambient(x, y) + c.heat as i32;
                    let harmful = if inside { HARMFUL_HEAT } else { HARMFUL_CONTACT };
                    if t > harmful {
                        e.hot_cells += 1;
                        e.immediate |= ph.hot && ph.kind == Kind::Liquid;
                    }
                    e.heat = e.heat.max((t - harmful).max(0) as f32 * HEAT_DAMAGE);
                    // Cold only from what it's in (freezing water, a frost
                    // cloud): ice or snow underfoot doesn't chill.
                    if inside {
                        e.immediate |= t < HARMFUL_COLD;
                        e.freeze = e.freeze.max((HARMFUL_COLD - t).max(0) as f32 * HEAT_DAMAGE);
                        e.cold = e.cold.max(((CHILLING_COLD - t) as f32 / 60.0).clamp(0.0, 1.0));
                    }
                }
                e.corrosion = e.corrosion.max(ph.corrosive as f32);
                let coats = mats.def(c.material).coats.is_some();
                if coats {
                    let add = if inside { 1.0 } else { TOUCH_SHARE };
                    match coating.iter_mut().find(|(m, _)| *m == c.material) {
                        Some((_, n)) => *n += add,
                        None => coating.push((c.material, add)),
                    }
                }
                if inside && ph.kind == Kind::Liquid {
                    liquid += 1;
                    if coats {
                        match inside_counts(&mut soaking, c.material) {
                            Some(n) => *n += 1,
                            None => soaking.push((c.material, 1)),
                        }
                    }
                } else if coats && touched.is_none() {
                    touched = Some(c.material);
                }
            }
        }
        let area = ((max.x - min.x + 1) * (max.y - min.y + 1)).max(1);
        e.submerged = liquid as f32 / area as f32;
        e.flames = (flames / area as f32).min(1.0);
        // A wick or a grazing fringe is safe. Past 1/8 coverage, feed the
        // normal fire rules (wetness, oil, resistance), capped at a partial
        // burn even if a rolling wave crosses the entire body.
        let covered = flash as f32 / area as f32;
        if covered > 0.125 {
            e.hot_cells += flash;
            e.ignites = true;
            e.flames = e.flames.max(((covered - 0.125) * 0.35).min(0.08));
        }
        e.coat = soaking.iter().max_by_key(|(_, n)| *n).map(|(m, _)| *m).or(touched);
        coating.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (slot, (m, n)) in e.coats.iter_mut().zip(coating) {
            *slot = Some((m, (n / area as f32).min(1.0)));
        }
        e
    }
}

fn inside_counts(v: &mut [(MaterialId, u32)], m: MaterialId) -> Option<&mut u32> {
    v.iter_mut().find(|(k, _)| *k == m).map(|(_, n)| n)
}
